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

@file:Suppress("PackageName")

package com.google.aetherux.render

import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Lightweight binary cursor reader/writer for exchanging structured sub-messages between the Rust
 * UPB core (`core/src/jni_node_tree.rs` and `core/src/jni_bridge.rs`) and Kotlin without
 * `com.google.protobuf:protobuf-javalite`.
 *
 * All wire parsing and serialization happens exclusively in Rust via UPB (`upb_Decode` /
 * `upb_Encode`). Across JNI, sub-messages that cannot be represented as flat scalar accessors are
 * transferred in a compact little-endian binary cursor format.
 */
internal class UpbBinaryCursor(bytes: ByteArray) {
  private val buf: ByteBuffer = ByteBuffer.wrap(bytes).order(ByteOrder.LITTLE_ENDIAN)

  val hasRemaining: Boolean
    get() = buf.hasRemaining()

  val remaining: Int
    get() = buf.remaining()

  fun readByte(): Int = buf.get().toInt() and 0xFF

  fun readBool(): Boolean = buf.get().toInt() != 0

  fun readInt(): Int = buf.int

  fun readLong(): Long = buf.long

  fun readFloat(): Float = buf.float

  fun readDouble(): Double = buf.double

  fun readBytes(): ByteArray {
    val len = buf.int
    if (len <= 0) return ByteArray(0)
    val out = ByteArray(len)
    buf.get(out)
    return out
  }

  fun readString(): String {
    val bytes = readBytes()
    if (bytes.isEmpty()) return ""
    return String(bytes, Charsets.UTF_8)
  }

  fun readNullableString(): String? {
    return if (readBool()) readString() else null
  }
}

internal class UpbBinaryWriter(initialCapacity: Int = 128) {
  private var buf: ByteBuffer = ByteBuffer.allocate(initialCapacity).order(ByteOrder.LITTLE_ENDIAN)

  private fun ensure(extra: Int) {
    if (buf.remaining() >= extra) return
    var cap = buf.capacity() * 2
    val needed = buf.position() + extra
    while (cap < needed) cap *= 2
    val next = ByteBuffer.allocate(cap).order(ByteOrder.LITTLE_ENDIAN)
    buf.flip()
    next.put(buf)
    buf = next
  }

  fun writeByte(v: Int) {
    ensure(1)
    buf.put(v.toByte())
  }

  fun writeBool(v: Boolean) {
    ensure(1)
    buf.put(if (v) 1.toByte() else 0.toByte())
  }

  fun writeInt(v: Int) {
    ensure(4)
    buf.putInt(v)
  }

  fun writeLong(v: Long) {
    ensure(8)
    buf.putLong(v)
  }

  fun writeFloat(v: Float) {
    ensure(4)
    buf.putFloat(v)
  }

  fun writeDouble(v: Double) {
    ensure(8)
    buf.putDouble(v)
  }

  fun writeBytes(bytes: ByteArray) {
    ensure(4 + bytes.size)
    buf.putInt(bytes.size)
    if (bytes.isNotEmpty()) {
      buf.put(bytes)
    }
  }

  fun writeString(s: String) {
    val bytes = s.toByteArray(Charsets.UTF_8)
    writeBytes(bytes)
  }

  fun toByteArray(): ByteArray {
    val out = ByteArray(buf.position())
    buf.flip()
    buf.get(out)
    return out
  }
}

/**
 * Pure-Kotlin representation of `google.api.expr.v1alpha1.Expr` decoded from UPB in Rust, plus the
 * UPB-serialized `rawBytes` for native AST evaluation via `AotEngine.evaluateAst`.
 */
class ClientExpr(
  val exprKindCase: ExprKindCase = ExprKindCase.EXPRKIND_NOT_SET,
  private val _constExpr: Constant? = null,
  private val _identExpr: Ident? = null,
  private val _selectExpr: Select? = null,
  private val _callExpr: Call? = null,
  val rawBytes: ByteArray = ByteArray(0),
) {
  enum class ExprKindCase {
    EXPRKIND_NOT_SET,
    CONST_EXPR,
    IDENT_EXPR,
    SELECT_EXPR,
    CALL_EXPR,
  }

  enum class ConstantKindCase {
    CONSTANTKIND_NOT_SET,
    NULL_VALUE,
    BOOL_VALUE,
    INT64_VALUE,
    UINT64_VALUE,
    DOUBLE_VALUE,
    STRING_VALUE,
    BYTES_VALUE,
  }

  data class Constant(
    val constantKindCase: ConstantKindCase = ConstantKindCase.CONSTANTKIND_NOT_SET,
    val boolValue: Boolean = false,
    val int64Value: Long = 0L,
    val uint64Value: Long = 0L,
    val doubleValue: Double = 0.0,
    val stringValue: String = "",
  ) {
    fun hasStringValue(): Boolean = constantKindCase == ConstantKindCase.STRING_VALUE

    fun hasInt64Value(): Boolean = constantKindCase == ConstantKindCase.INT64_VALUE

    fun hasUint64Value(): Boolean = constantKindCase == ConstantKindCase.UINT64_VALUE

    fun hasDoubleValue(): Boolean = constantKindCase == ConstantKindCase.DOUBLE_VALUE

    fun hasBoolValue(): Boolean = constantKindCase == ConstantKindCase.BOOL_VALUE
  }

  data class Ident(val name: String = "")

  class Select(
    private val _operand: ClientExpr? = null,
    val field: String = "",
    val testOnly: Boolean = false,
  ) {
    val operand: ClientExpr
      get() = _operand ?: DEFAULT

    fun hasOperand(): Boolean = _operand != null
  }

  class Call(
    private val _target: ClientExpr? = null,
    val function: String = "",
    val argsList: List<ClientExpr> = emptyList(),
  ) {
    val target: ClientExpr
      get() = _target ?: DEFAULT

    fun hasTarget(): Boolean = _target != null

    val argsCount: Int
      get() = argsList.size

    fun getArgs(index: Int): ClientExpr = argsList[index]
  }

  val constExpr: Constant
    get() = _constExpr ?: DEFAULT_CONSTANT

  val identExpr: Ident
    get() = _identExpr ?: DEFAULT_IDENT

  val selectExpr: Select
    get() = _selectExpr ?: DEFAULT_SELECT

  val callExpr: Call
    get() = _callExpr ?: DEFAULT_CALL

  fun hasConstExpr(): Boolean = exprKindCase == ExprKindCase.CONST_EXPR && _constExpr != null

  fun hasIdentExpr(): Boolean = exprKindCase == ExprKindCase.IDENT_EXPR && _identExpr != null

  fun hasSelectExpr(): Boolean = exprKindCase == ExprKindCase.SELECT_EXPR && _selectExpr != null

  fun hasCallExpr(): Boolean = exprKindCase == ExprKindCase.CALL_EXPR && _callExpr != null

  fun toByteArray(): ByteArray = rawBytes

  companion object {
    val DEFAULT_CONSTANT = Constant()
    val DEFAULT_IDENT = Ident()
    val DEFAULT_SELECT = Select()
    val DEFAULT_CALL = Call()
    val DEFAULT = ClientExpr()

    @JvmStatic fun getDefaultInstance(): ClientExpr = DEFAULT

    @JvmStatic
    fun parseFrom(bytes: ByteArray): ClientExpr {
      if (bytes.isEmpty()) return DEFAULT
      val buf = DirectJniBridge.nativeDecodeExpr(bytes) ?: return DEFAULT
      return ClientProtocolDecoder.readExpr(UpbBinaryCursor(buf))
    }
  }
}

/**
 * Pure-Kotlin representation of `com.google.aetherux.protocol.LiteralValue` decoded from UPB in
 * Rust.
 */
class ClientLiteralValue(
  private val _stringValue: String? = null,
  private val _doubleValue: Double? = null,
  private val _boolValue: Boolean? = null,
  private val _intValue: Long? = null,
  private val _itemsList: List<ClientLiteralValue>? = null,
  private val _fieldsMap: Map<String, ClientLiteralValue>? = null,
) {
  val stringValue: String
    get() = _stringValue ?: ""

  val doubleValue: Double
    get() = _doubleValue ?: 0.0

  val boolValue: Boolean
    get() = _boolValue ?: false

  val intValue: Long
    get() = _intValue ?: 0L

  val itemsList: List<ClientLiteralValue>
    get() = _itemsList ?: emptyList()

  val fieldsMap: Map<String, ClientLiteralValue>
    get() = _fieldsMap ?: emptyMap()

  val listValue: ClientLiteralValue
    get() = this

  val structValue: ClientLiteralValue
    get() = this

  fun hasStringValue(): Boolean = _stringValue != null

  fun hasDoubleValue(): Boolean = _doubleValue != null

  fun hasBoolValue(): Boolean = _boolValue != null

  fun hasIntValue(): Boolean = _intValue != null

  fun hasListValue(): Boolean = _itemsList != null

  fun hasStructValue(): Boolean = _fieldsMap != null

  companion object {
    val DEFAULT = ClientLiteralValue()

    @JvmStatic
    fun parseFrom(bytes: ByteArray): ClientLiteralValue {
      if (bytes.isEmpty()) return DEFAULT
      val buf = DirectJniBridge.nativeDecodeLiteralValue(bytes) ?: return DEFAULT
      return ClientProtocolDecoder.readLiteralValue(UpbBinaryCursor(buf))
    }
  }
}

/** Pure-Kotlin representation of `com.google.aetherux.protocol.StateBinding`. */
class ClientStateBinding(val key: String = "", private val _ast: ClientExpr? = null) {
  val ast: ClientExpr
    get() = _ast ?: ClientExpr.DEFAULT

  fun hasAst(): Boolean = _ast != null && _ast.rawBytes.isNotEmpty()
}

/**
 * Pure-Kotlin representation of `com.google.aetherux.protocol.SvgHitRegion` (`STATE_SEMANTICS.md`
 * §16.1).
 */
class ClientSvgHitRegion(
  val id: String = "",
  val kind: String = "",
  val label: String = "",
  val x: Float = 0f,
  val y: Float = 0f,
  val width: Float = 0f,
  val height: Float = 0f,
  val callback: String = "",
  val tooltip: String = "",
  /** Optional exact outline `[x0, y0, x1, y1, ...]` inside the bounds (§16.1). */
  val polygon: FloatArray = FloatArray(0),
  /** When positive, [polygon] is an open polyline hit within this distance. */
  val strokeSlop: Float = 0f,
  /** An edge's source id (`kind == "edge"`); empty otherwise. */
  val fromId: String = "",
  /** An edge's target id. */
  val toId: String = "",
) {
  /** The accessible name (§16.1): the label, else `from → to` for an edge, else the id. */
  val a11yName: String
    get() =
      when {
        label.isNotEmpty() -> label
        kind == "edge" && fromId.isNotEmpty() && toId.isNotEmpty() -> "$fromId → $toId"
        else -> id
      }
}

/**
 * Pure-Kotlin representation of `com.google.aetherux.protocol.SvgElement` for the fields rendered
 * on Android.
 */
class ClientSvgElement(
  val type: SvgElementType = SvgElementType.SVG_ELEMENT_TYPE_UNSPECIFIED,
  val viewBox: String = "",
  val preserveAspectRatio: String = "",
  private val _x: ClientExpr? = null,
  private val _y: ClientExpr? = null,
  private val _width: ClientExpr? = null,
  private val _height: ClientExpr? = null,
  private val _rx: ClientExpr? = null,
  private val _ry: ClientExpr? = null,
  private val _cx: ClientExpr? = null,
  private val _cy: ClientExpr? = null,
  private val _r: ClientExpr? = null,
  private val _x1: ClientExpr? = null,
  private val _y1: ClientExpr? = null,
  private val _x2: ClientExpr? = null,
  private val _y2: ClientExpr? = null,
  private val _d: ClientExpr? = null,
  private val _fill: ClientExpr? = null,
  private val _stroke: ClientExpr? = null,
  private val _strokeWidth: ClientExpr? = null,
  val hitRegions: List<ClientSvgHitRegion> = emptyList(),
  val childrenList: List<ClientSvgElement> = emptyList(),
  val needsAe2dAttributes: Boolean = false,
) {
  val x: ClientExpr
    get() = _x ?: ClientExpr.DEFAULT

  val y: ClientExpr
    get() = _y ?: ClientExpr.DEFAULT

  val width: ClientExpr
    get() = _width ?: ClientExpr.DEFAULT

  val height: ClientExpr
    get() = _height ?: ClientExpr.DEFAULT

  val rx: ClientExpr
    get() = _rx ?: ClientExpr.DEFAULT

  val ry: ClientExpr
    get() = _ry ?: ClientExpr.DEFAULT

  val cx: ClientExpr
    get() = _cx ?: ClientExpr.DEFAULT

  val cy: ClientExpr
    get() = _cy ?: ClientExpr.DEFAULT

  val r: ClientExpr
    get() = _r ?: ClientExpr.DEFAULT

  val x1: ClientExpr
    get() = _x1 ?: ClientExpr.DEFAULT

  val y1: ClientExpr
    get() = _y1 ?: ClientExpr.DEFAULT

  val x2: ClientExpr
    get() = _x2 ?: ClientExpr.DEFAULT

  val y2: ClientExpr
    get() = _y2 ?: ClientExpr.DEFAULT

  val d: ClientExpr
    get() = _d ?: ClientExpr.DEFAULT

  val fill: ClientExpr
    get() = _fill ?: ClientExpr.DEFAULT

  val stroke: ClientExpr
    get() = _stroke ?: ClientExpr.DEFAULT

  val strokeWidth: ClientExpr
    get() = _strokeWidth ?: ClientExpr.DEFAULT

  fun hasX(): Boolean = _x != null

  fun hasY(): Boolean = _y != null

  fun hasWidth(): Boolean = _width != null

  fun hasHeight(): Boolean = _height != null

  fun hasRx(): Boolean = _rx != null

  fun hasRy(): Boolean = _ry != null

  fun hasCx(): Boolean = _cx != null

  fun hasCy(): Boolean = _cy != null

  fun hasR(): Boolean = _r != null

  fun hasX1(): Boolean = _x1 != null

  fun hasY1(): Boolean = _y1 != null

  fun hasX2(): Boolean = _x2 != null

  fun hasY2(): Boolean = _y2 != null

  fun hasD(): Boolean = _d != null

  fun hasFill(): Boolean = _fill != null

  fun hasStroke(): Boolean = _stroke != null

  fun hasStrokeWidth(): Boolean = _strokeWidth != null
}

/** Pure-Kotlin representation of `com.google.aetherux.protocol.AnimationConfig` read from UPB. */
data class ClientAnimationConfig(
  val name: String = "",
  val durationMs: Int = 0,
  val direction: AnimationDirection = AnimationDirection.ANIMATION_DIRECTION_NORMAL,
  val repeatCount: Int = 0,
  val repeatMode: Int = 0,
  val curve: String = "",
  val triggerStateKey: String = "",
  val tracksList: List<TypedAnimationTrack> = emptyList(),
) {
  val tracksCount: Int
    get() = tracksList.size
}

// ============================================================================
// ClientAction & ClientCommand Hierarchy
// ============================================================================

class ClientSetStateParams(
  val key: String = "",
  private val _value: ClientLiteralValue? = null,
  private val _valueExpr: ClientExpr? = null,
  val keyExpr: ClientExpr? = null,
) {
  val value: ClientLiteralValue
    get() = _value ?: ClientLiteralValue.DEFAULT

  val valueExpr: ClientExpr
    get() = _valueExpr ?: ClientExpr.DEFAULT

  fun hasValue(): Boolean = _value != null

  fun hasValueExpr(): Boolean = _valueExpr != null && _valueExpr.rawBytes.isNotEmpty()

  fun hasKeyExpr(): Boolean = keyExpr != null && keyExpr.rawBytes.isNotEmpty()
}

data class ClientToggleStateParams(val key: String = "")

class ClientNavigateParams(
  val screenId: String = "",
  private val _screenIdExpr: ClientExpr? = null,
  val replace: Boolean = false,
  val historyDelta: Int = 0,
  val prefetchStrategy: PrefetchStrategy = PrefetchStrategy.PREFETCH_STRATEGY_UNSPECIFIED,
  val transition: ScreenTransition = ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED,
) {
  val screenIdExpr: ClientExpr
    get() = _screenIdExpr ?: ClientExpr.DEFAULT

  fun hasScreenIdExpr(): Boolean = _screenIdExpr != null && _screenIdExpr.rawBytes.isNotEmpty()
}

class ClientDelayedCommandParams(
  val delayMs: Int = 0,
  private val _command: ClientCommand? = null,
  val delayMsExpr: ClientExpr? = null,
) {
  val command: ClientCommand
    get() = _command ?: ClientCommand.DEFAULT

  fun hasCommand(): Boolean = _command != null
}

data class ClientParallelCommandParams(
  val commandsList: List<ClientCommand> = emptyList(),
  val onSuccessList: List<ClientCommand> = emptyList(),
  val onErrorList: List<ClientCommand> = emptyList(),
  val errorStateKey: String = "",
) {
  val commandsCount: Int
    get() = commandsList.size

  val onSuccessCount: Int
    get() = onSuccessList.size

  val onErrorCount: Int
    get() = onErrorList.size
}

class ClientServerActionParams(
  val url: String = "",
  val paramsMap: Map<String, ClientLiteralValue> = emptyMap(),
  val targetStateKey: String = "",
  val onSuccessList: List<ClientCommand> = emptyList(),
  val onErrorList: List<ClientCommand> = emptyList(),
  val errorStateKey: String = "",
  private val _optimisticState: ClientExpr? = null,
  val rollbackOnError: Boolean = false,
  val rollbackId: String = "",
  val targetBinding: String = "",
  val encType: FormEncType = FormEncType.FORM_ENC_TYPE_UNSPECIFIED,
  /** `ActionTransport` number (`layout.proto`); 0 / 1 = HTTP+JSON, 2 = gRPC. */
  val mobileTransport: Int = 0,
  /** `/package.Service/Method` when [mobileTransport] is gRPC. */
  val grpcPath: String = "",
  /** Origin the gRPC call goes to; empty means the configured server base URL. */
  val endpointOrigin: String = "",
  /** Per-call deadline in milliseconds; 0 means none. */
  val timeoutMs: Int = 0,
  val responseMode: Int = 0,
  val method: Int = 0,
  val urlExpr: ClientExpr? = null,
  val paramsExpr: ClientExpr? = null,
  val headersExpr: ClientExpr? = null,
  val bodyExpr: ClientExpr? = null,
  val responseBinding: String = "",
  val httpErrorsSucceed: Boolean = false,
  val responseAsText: Boolean = false,
  /**
   * `EndpointAuth` number (`layout.proto`): 0 = none, 1 = cookie, 2 = bearer, 3 = session. The
   * request still carries credentials only where `aetherux_client_auth_attachment` allows.
   */
  val auth: Int = 0,
) {
  val optimisticState: ClientExpr
    get() = _optimisticState ?: ClientExpr.DEFAULT

  fun hasOptimisticState(): Boolean =
    _optimisticState != null && _optimisticState.rawBytes.isNotEmpty()
}

data class ClientFetchResourceParams(
  val resourceId: String = "",
  val url: String = "",
  val forceRefetch: Boolean = false,
  val urlExpr: ClientExpr? = null,
  val targetBinding: String = "",
  val onSuccessList: List<ClientCommand> = emptyList(),
  val onErrorList: List<ClientCommand> = emptyList(),
  val errorStateKey: String = "",
) {
  val onSuccessCount: Int
    get() = onSuccessList.size

  val onErrorCount: Int
    get() = onErrorList.size
}

data class ClientInvalidateResourcesParams(
  val tagPattern: String = "",
  val tagPatternExpr: ClientExpr? = null,
)

data class ClientFocusNodeParams(
  val targetNodeId: String = "",
  val selectAll: Boolean = false,
  val targetNodeIdExpr: ClientExpr? = null,
)

data class ClientBlurNodeParams(
  val targetNodeId: String = "",
  val targetNodeIdExpr: ClientExpr? = null,
)

data class ClientScrollIntoViewParams(
  val targetNodeId: String = "",
  val animated: Boolean = false,
  val alignBlock: String = "",
  val targetNodeIdExpr: ClientExpr? = null,
)

data class ClientScrollNodeParams(
  val targetNodeId: String = "",
  val x: Float = 0f,
  val y: Float = 0f,
  val deltaX: Float = 0f,
  val deltaY: Float = 0f,
  val relative: Boolean = false,
  val animated: Boolean = false,
  /** `item_index`: a logical item to scroll to; null when unset. */
  val itemIndex: Int? = null,
  /** `item_index_expr`: wins over [itemIndex]. */
  val itemIndexExpr: ClientExpr? = null,
  /** "start" | "center" | "end" | "nearest"; empty is the snap alignment, else start. */
  val align: String = "",
  val autoAdvanceIntervalMs: Int = 0,
  val autoAdvanceLoop: Boolean = false,
  val autoAdvanceCancelOnInteraction: Boolean = true,
  val durationMs: Int? = null,
  val targetNodeIdExpr: ClientExpr? = null,
  val xExpr: ClientExpr? = null,
  val yExpr: ClientExpr? = null,
) {
  /** Whether this scrolls to a logical item rather than an offset. */
  fun targetsItem(): Boolean =
    itemIndex != null || (itemIndexExpr != null && itemIndexExpr.rawBytes.isNotEmpty())
}

data class ClientMediaControlParams(
  val targetNodeId: String = "",
  val command: MediaCommand = MediaCommand.MEDIA_COMMAND_PLAY,
  val seekTimeSeconds: Float = 0f,
  val muted: Boolean = false,
  val volume: Float = 0f,
  val playbackRate: Float = 1f,
  val targetNodeIdExpr: ClientExpr? = null,
  val seekTimeSecondsExpr: ClientExpr? = null,
  val mutedExpr: ClientExpr? = null,
  val volumeExpr: ClientExpr? = null,
  val playbackRateExpr: ClientExpr? = null,
)

class ClientDialogParams(
  private val _dialogType: DialogParams.DialogType? = null,
  val targetNodeId: String = "",
  val open: Boolean = false,
  val modal: Boolean = false,
  val message: String = "",
  val title: String = "",
  val targetStateKey: String = "",
  val targetBinding: String = "",
  /** Empty is the platform's "OK". */
  val confirmLabel: String = "",
  /** Empty is the platform's "Cancel". */
  val cancelLabel: String = "",
  /** Run after the result key is written, on confirm (ALERT: OK). */
  val onConfirmList: List<ClientCommand> = emptyList(),
  /** Run after the result key is written, on cancel or dismissal. */
  val onCancelList: List<ClientCommand> = emptyList(),
  /** `DialogParams.presentation` as its enum number (close-top-most with an empty target). */
  val presentation: Int = 0,
  val messageExpr: ClientExpr? = null,
  val titleExpr: ClientExpr? = null,
) {
  val dialogType: DialogParams.DialogType
    get() = _dialogType ?: DialogParams.DialogType.ALERT

  fun hasDialogType(): Boolean = _dialogType != null

  fun withOverrides(
    title: String = this.title,
    message: String = this.message,
    dialogType: DialogParams.DialogType? = this._dialogType,
  ): ClientDialogParams =
    ClientDialogParams(
      _dialogType = dialogType,
      targetNodeId = targetNodeId,
      open = open,
      modal = modal,
      message = message,
      title = title,
      targetStateKey = targetStateKey,
      targetBinding = targetBinding,
      confirmLabel = confirmLabel,
      cancelLabel = cancelLabel,
      onConfirmList = onConfirmList,
      onCancelList = onCancelList,
      presentation = presentation,
      messageExpr = messageExpr,
      titleExpr = titleExpr,
    )
}

class ClientToggleClassParams(
  val targetNodeId: String = "",
  val className: String = "",
  private val _toggle: Boolean? = null,
  val targetNodeIdExpr: ClientExpr? = null,
  val classNameExpr: ClientExpr? = null,
) {
  val toggle: Boolean
    get() = _toggle ?: false

  fun hasToggle(): Boolean = _toggle != null
}

data class ClientSetMetadataParams(val title: String = "", val titleExpr: ClientExpr? = null)

data class ClientHapticParams(
  val pattern: HapticPattern = HapticPattern.HAPTIC_PATTERN_SELECTION,
  val durationMs: Int = 0,
  val intensity: Float = 0f,
)

data class ClientClipboardParams(
  val action: ClipboardParams.Action = ClipboardParams.Action.READ,
  val text: String = "",
  val targetStateKey: String = "",
  val targetBinding: String = "",
  val textExpr: ClientExpr? = null,
  val onSuccessList: List<ClientCommand> = emptyList(),
  val onErrorList: List<ClientCommand> = emptyList(),
  val errorStateKey: String = "",
) {
  val onSuccessCount: Int
    get() = onSuccessList.size

  val onErrorCount: Int
    get() = onErrorList.size
}

data class ClientShareFile(
  val filename: String = "",
  val mimeType: String = "",
  val data: ByteArray = ByteArray(0),
  val url: String = "",
  val filenameExpr: ClientExpr? = null,
  val mimeTypeExpr: ClientExpr? = null,
  val dataExpr: ClientExpr? = null,
  val urlExpr: ClientExpr? = null,
) {
  override fun equals(other: Any?): Boolean {
    if (this === other) return true
    if (other !is ClientShareFile) return false
    return filename == other.filename &&
      mimeType == other.mimeType &&
      data.contentEquals(other.data) &&
      url == other.url &&
      filenameExpr == other.filenameExpr &&
      mimeTypeExpr == other.mimeTypeExpr &&
      dataExpr == other.dataExpr &&
      urlExpr == other.urlExpr
  }

  override fun hashCode(): Int {
    var result = filename.hashCode()
    result = 31 * result + mimeType.hashCode()
    result = 31 * result + data.contentHashCode()
    result = 31 * result + url.hashCode()
    result = 31 * result + (filenameExpr?.hashCode() ?: 0)
    result = 31 * result + (mimeTypeExpr?.hashCode() ?: 0)
    result = 31 * result + (dataExpr?.hashCode() ?: 0)
    result = 31 * result + (urlExpr?.hashCode() ?: 0)
    return result
  }
}

data class ClientShareParams(
  val title: String = "",
  val text: String = "",
  val url: String = "",
  val dialogTitle: String = "",
  val titleExpr: ClientExpr? = null,
  val textExpr: ClientExpr? = null,
  val urlExpr: ClientExpr? = null,
  val dialogTitleExpr: ClientExpr? = null,
  val filesList: List<ClientShareFile> = emptyList(),
  val blobId: String = "",
)

data class ClientCameraParams(
  val action: CameraParams.Action = CameraParams.Action.SCAN_QR,
  val targetStateKey: String = "",
  val facing: CameraParams.Facing = CameraParams.Facing.FACING_DEFAULT,
  val quality: Float = 0f,
  val allowEditing: Boolean = false,
  val targetBinding: String = "",
  /** Runs after the result is written (STATE_SEMANTICS.md §19). */
  val onSuccessList: List<ClientCommand> = emptyList(),
  /** Runs after the error message is written to [errorStateKey]; "Cancelled" on dismissal. */
  val onErrorList: List<ClientCommand> = emptyList(),
  val errorStateKey: String = "",
)

data class ClientSerializeFormParams(
  val formNodeId: String = "",
  val targetBinding: String = "",
  val targetStateKey: String = "",
)

data class ClientBatchParams(val commandsList: List<ClientCommand> = emptyList()) {
  val commandsCount: Int
    get() = commandsList.size
}

/**
 * `ConditionalParams`: [condition] is evaluated once at dispatch; [thenCommandsList] runs iff it is
 * `true`, [elseCommandsList] otherwise (an evaluation error included). STATE_SEMANTICS.md §18.
 */
class ClientConditionalParams(
  private val _condition: ClientExpr? = null,
  val thenCommandsList: List<ClientCommand> = emptyList(),
  val elseCommandsList: List<ClientCommand> = emptyList(),
) {
  val condition: ClientExpr
    get() = _condition ?: ClientExpr.DEFAULT

  fun hasCondition(): Boolean = _condition != null
}

/**
 * `SetTimerParams` (STATE_SEMANTICS.md §11.2): runs [commandsList] after the interval and, with
 * [repeat], every interval until cancelled. A non-empty id replaces the active timer with that id.
 */
class ClientSetTimerParams(
  val timerId: String = "",
  private val _timerIdExpr: ClientExpr? = null,
  val intervalMs: Int = 0,
  private val _intervalMsExpr: ClientExpr? = null,
  val repeat: Boolean = false,
  val commandsList: List<ClientCommand> = emptyList(),
) {
  val timerIdExpr: ClientExpr
    get() = _timerIdExpr ?: ClientExpr.DEFAULT

  fun hasTimerIdExpr(): Boolean = _timerIdExpr != null

  val intervalMsExpr: ClientExpr
    get() = _intervalMsExpr ?: ClientExpr.DEFAULT

  fun hasIntervalMsExpr(): Boolean = _intervalMsExpr != null
}

/** `CancelTimerParams`: cancels the active timer with the evaluated id. */
class ClientCancelTimerParams(
  val timerId: String = "",
  private val _timerIdExpr: ClientExpr? = null,
) {
  val timerIdExpr: ClientExpr
    get() = _timerIdExpr ?: ClientExpr.DEFAULT

  fun hasTimerIdExpr(): Boolean = _timerIdExpr != null
}

/**
 * `ForEachParams`: runs [commandsList] once per element of [listExpr]'s list (at most 256), with
 * [itemBinding] (and [indexBinding], when set) added to the row scope.
 */
class ClientForEachParams(
  private val _listExpr: ClientExpr? = null,
  val itemBinding: String = "",
  val indexBinding: String = "",
  val commandsList: List<ClientCommand> = emptyList(),
) {
  val listExpr: ClientExpr
    get() = _listExpr ?: ClientExpr.DEFAULT

  fun hasListExpr(): Boolean = _listExpr != null
}

/** One `LetBinding`: [name] bound to [valueExpr]'s value. */
class ClientLetBinding(val name: String = "", private val _valueExpr: ClientExpr? = null) {
  val valueExpr: ClientExpr
    get() = _valueExpr ?: ClientExpr.DEFAULT

  fun hasValueExpr(): Boolean = _valueExpr != null
}

/** `LetParams`: runs [commandsList] with [bindingsList] added to the row scope, in order. */
class ClientLetParams(
  val bindingsList: List<ClientLetBinding> = emptyList(),
  val commandsList: List<ClientCommand> = emptyList(),
)

/** `AuthParams`: authentication lifecycle command (`STATE_SEMANTICS.md` §22). */
class ClientAuthParams(
  val op: AuthParams.Op = AuthParams.Op.AUTH_OP_SIGN_IN,
  val accountId: String = "",
  private val _accountIdExpr: ClientExpr? = null,
  val loginHint: String = "",
  val onSuccessList: List<ClientCommand> = emptyList(),
  val onErrorList: List<ClientCommand> = emptyList(),
) {
  val accountIdExpr: ClientExpr
    get() = _accountIdExpr ?: ClientExpr.DEFAULT

  fun hasAccountIdExpr(): Boolean = _accountIdExpr != null && _accountIdExpr.rawBytes.isNotEmpty()
}

/**
 * `NotificationsParams`: push notification permission & registration command (`STATE_SEMANTICS.md`
 * §25).
 */
class ClientNotificationsParams(
  val op: NotificationsParams.Op = NotificationsParams.Op.NOTIFICATIONS_OP_REQUEST_PERMISSION,
  val onSuccessList: List<ClientCommand> = emptyList(),
  val onErrorList: List<ClientCommand> = emptyList(),
)

class ClientSetLocaleParams(val locale: String = "", private val _localeExpr: ClientExpr? = null) {
  val localeExpr: ClientExpr
    get() = _localeExpr ?: ClientExpr.DEFAULT

  fun hasLocaleExpr(): Boolean = _localeExpr != null
}

class ClientPatchEntitiesParams(val rawBytes: ByteArray = ByteArray(0))

/**
 * `InvokeHostFunctionParams`: a call to a function the host app registered by id. [args] are CEL
 * expressions evaluated at dispatch; [payload] is an opaque message of type [payloadType].
 */
class ClientInvokeHostFunctionParams(
  val functionId: String = "",
  val instanceId: String = "",
  val args: Map<String, ClientExpr> = emptyMap(),
  val payload: ByteArray = ByteArray(0),
  val payloadType: String = "",
  /** `InvokeHostFunctionParams.pass_event`: hand the dispatch-time `$event` to the host. */
  val passEvent: Boolean = false,
)

class ClientCommand(
  val type: CommandType = CommandType.COMMAND_TYPE_SET_STATE,
  private val _setStateParams: ClientSetStateParams? = null,
  private val _toggleStateParams: ClientToggleStateParams? = null,
  private val _navigateParams: ClientNavigateParams? = null,
  private val _delayedCommandParams: ClientDelayedCommandParams? = null,
  private val _parallelCommandParams: ClientParallelCommandParams? = null,
  private val _serverActionParams: ClientServerActionParams? = null,
  private val _fetchResourceParams: ClientFetchResourceParams? = null,
  private val _invalidateResourcesParams: ClientInvalidateResourcesParams? = null,
  private val _focusNodeParams: ClientFocusNodeParams? = null,
  private val _blurNodeParams: ClientBlurNodeParams? = null,
  private val _scrollIntoViewParams: ClientScrollIntoViewParams? = null,
  private val _scrollNodeParams: ClientScrollNodeParams? = null,
  private val _mediaControlParams: ClientMediaControlParams? = null,
  private val _dialogParams: ClientDialogParams? = null,
  private val _toggleClassParams: ClientToggleClassParams? = null,
  private val _setMetadataParams: ClientSetMetadataParams? = null,
  private val _hapticParams: ClientHapticParams? = null,
  private val _clipboardParams: ClientClipboardParams? = null,
  private val _shareParams: ClientShareParams? = null,
  private val _cameraParams: ClientCameraParams? = null,
  private val _serializeFormParams: ClientSerializeFormParams? = null,
  private val _batchParams: ClientBatchParams? = null,
  private val _setLocaleParams: ClientSetLocaleParams? = null,
  private val _patchEntitiesParams: ClientPatchEntitiesParams? = null,
  private val _invokeHostFunctionParams: ClientInvokeHostFunctionParams? = null,
  private val _conditionalParams: ClientConditionalParams? = null,
  private val _setTimerParams: ClientSetTimerParams? = null,
  private val _cancelTimerParams: ClientCancelTimerParams? = null,
  private val _forEachParams: ClientForEachParams? = null,
  private val _letParams: ClientLetParams? = null,
  private val _authParams: ClientAuthParams? = null,
  private val _notificationsParams: ClientNotificationsParams? = null,
  var once: Boolean = false,
  var onceKey: ClientExpr? = null,
) {
  fun hasOnceKey(): Boolean = onceKey != null && onceKey!!.rawBytes.isNotEmpty()

  val invokeHostFunctionParams: ClientInvokeHostFunctionParams
    get() = _invokeHostFunctionParams ?: ClientInvokeHostFunctionParams()

  fun hasInvokeHostFunctionParams(): Boolean = _invokeHostFunctionParams != null

  val conditionalParams: ClientConditionalParams
    get() = _conditionalParams ?: ClientConditionalParams()

  fun hasConditionalParams(): Boolean = _conditionalParams != null

  val setTimerParams: ClientSetTimerParams
    get() = _setTimerParams ?: ClientSetTimerParams()

  fun hasSetTimerParams(): Boolean = _setTimerParams != null

  val cancelTimerParams: ClientCancelTimerParams
    get() = _cancelTimerParams ?: ClientCancelTimerParams()

  fun hasCancelTimerParams(): Boolean = _cancelTimerParams != null

  val forEachParams: ClientForEachParams
    get() = _forEachParams ?: ClientForEachParams()

  fun hasForEachParams(): Boolean = _forEachParams != null

  val letParams: ClientLetParams
    get() = _letParams ?: ClientLetParams()

  fun hasLetParams(): Boolean = _letParams != null

  val authParams: ClientAuthParams
    get() = _authParams ?: ClientAuthParams()

  fun hasAuthParams(): Boolean = _authParams != null

  val notificationsParams: ClientNotificationsParams
    get() = _notificationsParams ?: ClientNotificationsParams()

  fun hasNotificationsParams(): Boolean = _notificationsParams != null

  val setStateParams: ClientSetStateParams
    get() = _setStateParams ?: ClientSetStateParams()

  val toggleStateParams: ClientToggleStateParams
    get() = _toggleStateParams ?: ClientToggleStateParams()

  val navigateParams: ClientNavigateParams
    get() = _navigateParams ?: ClientNavigateParams()

  val delayedCommandParams: ClientDelayedCommandParams
    get() = _delayedCommandParams ?: ClientDelayedCommandParams()

  val parallelCommandParams: ClientParallelCommandParams
    get() = _parallelCommandParams ?: ClientParallelCommandParams()

  val serverActionParams: ClientServerActionParams
    get() = _serverActionParams ?: ClientServerActionParams()

  val fetchResourceParams: ClientFetchResourceParams
    get() = _fetchResourceParams ?: ClientFetchResourceParams()

  val invalidateResourcesParams: ClientInvalidateResourcesParams
    get() = _invalidateResourcesParams ?: ClientInvalidateResourcesParams()

  val focusNodeParams: ClientFocusNodeParams
    get() = _focusNodeParams ?: ClientFocusNodeParams()

  val blurNodeParams: ClientBlurNodeParams
    get() = _blurNodeParams ?: ClientBlurNodeParams()

  val scrollIntoViewParams: ClientScrollIntoViewParams
    get() = _scrollIntoViewParams ?: ClientScrollIntoViewParams()

  val scrollNodeParams: ClientScrollNodeParams
    get() = _scrollNodeParams ?: ClientScrollNodeParams()

  val mediaControlParams: ClientMediaControlParams
    get() = _mediaControlParams ?: ClientMediaControlParams()

  val dialogParams: ClientDialogParams
    get() = _dialogParams ?: ClientDialogParams()

  val toggleClassParams: ClientToggleClassParams
    get() = _toggleClassParams ?: ClientToggleClassParams()

  val setMetadataParams: ClientSetMetadataParams
    get() = _setMetadataParams ?: ClientSetMetadataParams()

  val hapticParams: ClientHapticParams
    get() = _hapticParams ?: ClientHapticParams()

  val clipboardParams: ClientClipboardParams
    get() = _clipboardParams ?: ClientClipboardParams()

  val shareParams: ClientShareParams
    get() = _shareParams ?: ClientShareParams()

  val cameraParams: ClientCameraParams
    get() = _cameraParams ?: ClientCameraParams()

  val serializeFormParams: ClientSerializeFormParams
    get() = _serializeFormParams ?: ClientSerializeFormParams()

  val batchParams: ClientBatchParams
    get() = _batchParams ?: ClientBatchParams()

  val setLocaleParams: ClientSetLocaleParams
    get() = _setLocaleParams ?: ClientSetLocaleParams()

  val patchEntitiesParams: ClientPatchEntitiesParams
    get() = _patchEntitiesParams ?: ClientPatchEntitiesParams()

  fun hasSetStateParams(): Boolean = _setStateParams != null

  fun hasToggleStateParams(): Boolean = _toggleStateParams != null

  fun hasNavigateParams(): Boolean = _navigateParams != null

  fun hasDelayedCommandParams(): Boolean = _delayedCommandParams != null

  fun hasParallelCommandParams(): Boolean = _parallelCommandParams != null

  fun hasServerActionParams(): Boolean = _serverActionParams != null

  fun hasFetchResourceParams(): Boolean = _fetchResourceParams != null

  fun hasInvalidateResourcesParams(): Boolean = _invalidateResourcesParams != null

  fun hasFocusNodeParams(): Boolean = _focusNodeParams != null

  fun hasBlurNodeParams(): Boolean = _blurNodeParams != null

  fun hasScrollIntoViewParams(): Boolean = _scrollIntoViewParams != null

  fun hasScrollNodeParams(): Boolean = _scrollNodeParams != null

  fun hasMediaControlParams(): Boolean = _mediaControlParams != null

  fun hasDialogParams(): Boolean = _dialogParams != null

  fun hasToggleClassParams(): Boolean = _toggleClassParams != null

  fun hasSetMetadataParams(): Boolean = _setMetadataParams != null

  fun hasHapticParams(): Boolean = _hapticParams != null

  fun hasClipboardParams(): Boolean = _clipboardParams != null

  fun hasShareParams(): Boolean = _shareParams != null

  fun hasCameraParams(): Boolean = _cameraParams != null

  fun hasSerializeFormParams(): Boolean = _serializeFormParams != null

  fun hasBatchParams(): Boolean = _batchParams != null

  fun hasSetLocaleParams(): Boolean = _setLocaleParams != null

  fun hasPatchEntitiesParams(): Boolean = _patchEntitiesParams != null

  companion object {
    val DEFAULT = ClientCommand()

    @JvmStatic
    fun parseFrom(bytes: ByteArray): ClientCommand {
      val buf = DirectJniBridge.nativeDecodeCommand(bytes) ?: return DEFAULT
      return ClientProtocolDecoder.readCommand(UpbBinaryCursor(buf))
    }
  }
}

data class ClientAction(
  val trigger: String = "",
  val scriptPayload: String = "",
  val commandsList: List<ClientCommand> = emptyList(),
  val debounceMs: Int = 0,
  val throttleMs: Int = 0,
  /** `Action.commands_ref`: evaluated at dispatch to command-table keys (see `AotEngine`). */
  val commandsRef: ClientExpr? = null,
  /**
   * `Action.row_scope`: the list-row loop variables the core stamped on the action when it mounted
   * it inside a repeater. Opaque here; handed back to the engine for `commands_ref` and
   * `INVOKE_HOST_FUNCTION` args.
   */
  val rowScope: ClientRowScope = ClientRowScope.NONE,
  /** `Action.once`: fire at most once per node instance, or per [onceKey] for the session. */
  val once: Boolean = false,
  /** `Action.intersection_ratio`: visibility threshold in [0, 1]. */
  val intersectionRatio: Float = 0f,
  /** `Action.intersection_direction` as its enum number (0 = the trigger's default). */
  val intersectionDirection: Int = 0,
  /** `Action.dwell_ms`. */
  val dwellMs: Int = 0,
  /** `Action.intersection_exit_ratio`; null when unset (use [intersectionRatio]). */
  val intersectionExitRatio: Float? = null,
  /** `Action.once_key`: evaluated at dispatch to the session dedupe key. */
  val onceKey: ClientExpr? = null,
  /** `Action.visibility_group` for onActive / onInactive. */
  val visibilityGroup: String = "",
) {
  val commandsCount: Int
    get() = commandsList.size

  fun hasCommandsRef(): Boolean = commandsRef != null && commandsRef.rawBytes.isNotEmpty()

  fun hasOnceKey(): Boolean = onceKey != null && onceKey.rawBytes.isNotEmpty()

  companion object {
    val DEFAULT = ClientAction()

    @JvmStatic
    fun parseFrom(bytes: ByteArray): ClientAction {
      val buf = DirectJniBridge.nativeDecodeAction(bytes) ?: return DEFAULT
      return ClientProtocolDecoder.readAction(UpbBinaryCursor(buf))
    }
  }
}

/**
 * A serialized `LiteralStruct` of list-row loop variables (`Action.row_scope`), compared by content
 * so a [ClientAction] keeps value equality. Empty [bytes] bind nothing.
 */
class ClientRowScope(val bytes: ByteArray) {
  override fun equals(other: Any?): Boolean =
    other is ClientRowScope && bytes.contentEquals(other.bytes)

  override fun hashCode(): Int = bytes.contentHashCode()

  companion object {
    val NONE = ClientRowScope(ByteArray(0))
  }
}

// ============================================================================
// Canvas, Navigation, StateDelta, PluginCall, PluginResult, LogBatch
// ============================================================================

class ClientCanvasCommand(
  val opCase: OpCase = OpCase.OP_NOT_SET,
  val strokeStyle: StrokeStyle = StrokeStyle(),
  val fillStyle: FillStyle = FillStyle(),
  val moveTo: PointOp = PointOp(),
  val lineTo: PointOp = PointOp(),
  val drawRect: RectOp = RectOp(),
  val cubicTo: CubicOp = CubicOp(),
) {
  enum class OpCase {
    STROKE_STYLE,
    FILL_STYLE,
    BEGIN_PATH,
    MOVE_TO,
    LINE_TO,
    DRAW_RECT,
    CUBIC_TO,
    STROKE,
    FILL,
    OP_NOT_SET,
  }

  data class StrokeStyle(val color: String = "", val width: Float = 0f)

  data class FillStyle(val color: String = "")

  data class PointOp(val x: Float = 0f, val y: Float = 0f)

  data class RectOp(val x: Float = 0f, val y: Float = 0f, val w: Float = 0f, val h: Float = 0f)

  data class CubicOp(
    val cp1X: Float = 0f,
    val cp1Y: Float = 0f,
    val cp2X: Float = 0f,
    val cp2Y: Float = 0f,
    val x: Float = 0f,
    val y: Float = 0f,
  )
}

class ClientNavigationCommand(
  val type: String = "",
  val path: String = "",
  val paramsMap: Map<String, String> = emptyMap(),
  val transition: ScreenTransition = ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED,
  val layoutBytes: ByteArray = ByteArray(0),
)

data class ClientNavigationPayload(val commandsList: List<ClientNavigationCommand> = emptyList()) {
  val commandsCount: Int
    get() = commandsList.size

  companion object {
    @JvmStatic
    fun parseFrom(bytes: ByteArray): ClientNavigationPayload {
      if (bytes.isEmpty()) return ClientNavigationPayload()
      val buf = DirectJniBridge.nativeDecodeNavigationPayload(bytes)
      return ClientProtocolDecoder.decodeNavigationPayloadBuffer(buf)
    }
  }
}

class ClientStatePatchOperation(
  val op: PatchOpType = PatchOpType.PATCH_OP_REPLACE,
  val path: String = "",
  private val _statePath: String? = null,
  private val _sessionPath: String? = null,
  private val _storagePath: String? = null,
  private val _entityId: String? = null,
  private val _setId: String? = null,
  val fromPath: String = "",
  private val _value: ClientLiteralValue? = null,
  val rawValueJson: ByteArray = ByteArray(0),
) {
  val statePath: String
    get() = _statePath ?: ""

  val sessionPath: String
    get() = _sessionPath ?: ""

  val storagePath: String
    get() = _storagePath ?: ""

  val entityId: String
    get() = _entityId ?: ""

  val setId: String
    get() = _setId ?: ""

  val value: ClientLiteralValue
    get() = _value ?: ClientLiteralValue.DEFAULT

  fun hasStatePath(): Boolean = _statePath != null

  fun hasSessionPath(): Boolean = _sessionPath != null

  fun hasStoragePath(): Boolean = _storagePath != null

  fun hasEntityId(): Boolean = _entityId != null

  fun hasSetId(): Boolean = _setId != null

  fun hasValue(): Boolean = _value != null
}

data class ClientStateDelta(
  val baseVersion: String = "",
  val targetVersion: String = "",
  val operationsList: List<ClientStatePatchOperation> = emptyList(),
) {
  val operationsCount: Int
    get() = operationsList.size

  companion object {
    @JvmStatic
    fun parseFrom(bytes: ByteArray): ClientStateDelta {
      if (bytes.isEmpty()) return ClientStateDelta()
      val buf = DirectJniBridge.nativeDecodeStateDelta(bytes)
      return ClientProtocolDecoder.decodeStateDeltaBuffer(buf)
    }
  }
}

data class ClientRouterPushRequest(
  val path: String = "",
  val transition: ScreenTransition = ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED,
)

data class ClientRouterReplaceRequest(
  val path: String = "",
  val transition: ScreenTransition = ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED,
)

data class ClientRouterUpdateLocationRequest(
  val search: String = "",
  val hash: String = "",
  val stateJson: String = "null",
  val hasTitle: Boolean = false,
  val title: String = "",
  val replace: Boolean = false,
)

data class ClientRouterLocationSubscribeRequest(val subscriptionId: String = "")

data class ClientRouterLocationUnsubscribeRequest(val subscriptionId: String = "")

data class ClientOpenUrlRequest(val url: String = "")

data class ClientBiometricAuthRequest(val reason: String = "")

data class ClientTimerSetRequest(val delayMs: Long = 0L)

data class ClientTimerClearRequest(val timerId: String = "")

data class ClientSecretHeaderRef(
  val headerName: String = "",
  val secretKey: String = "",
  val prefix: String = "",
)

data class ClientMultipartPart(
  val name: String = "",
  val value: String = "",
  val blobId: String = "",
  val filename: String = "",
)

data class ClientBlobSubstitution(
  val placeholder: String = "",
  val blobId: String = "",
  val encoding: String = "",
)

data class ClientHttpFetchRequest(
  val url: String = "",
  val method: String = "",
  val headersMap: Map<String, String> = emptyMap(),
  val body: String = "",
  val timeoutMs: Int = 0,
  val maxBytes: Int = 0,
  val requestId: String = "",
  val cacheMode: String = "",
  val secretHeadersList: List<ClientSecretHeaderRef> = emptyList(),
  val responseType: String = "",
  val bodyBlobId: String = "",
  val bodyMultipartList: List<ClientMultipartPart> = emptyList(),
  val bodyBlobSubstitutionsList: List<ClientBlobSubstitution> = emptyList(),
)

data class ClientSecureStorageSetRequest(
  val key: String = "",
  val value: String = "",
  val allowedHostsList: List<String> = emptyList(),
) {
  override fun toString(): String =
    "ClientSecureStorageSetRequest(key=$key, value=<redacted>, allowedHostsList=$allowedHostsList)"
}

data class ClientSecureStorageHasRequest(val key: String = "")

data class ClientSecureStorageRemoveRequest(val key: String = "")

data class ClientBlobStatRequest(val blobId: String = "")

data class ClientBlobReleaseRequest(val blobId: String = "")

data class ClientBlobUrlRequest(val blobId: String = "")

data class ClientHttpAbortRequest(val requestId: String = "")

data class ClientFilePickerRequest(
  val mimeTypesList: List<String> = emptyList(),
  val multiple: Boolean = false,
  val returnHandles: Boolean = false,
)

data class ClientSseSubscribeRequest(
  val subscriptionId: String = "",
  val channelsList: List<String> = emptyList(),
  val endpoint: String = "",
  val noReconnect: Boolean = false,
)

data class ClientSseUnsubscribeRequest(val subscriptionId: String = "")

data class ClientHostInvokeRequest(val functionId: String = "", val argsJson: String = "")

class ClientNodeMethodRequest(
  val targetNodeId: String = "",
  val method: NodeMethodRequest.Method = NodeMethodRequest.Method.NODE_METHOD_BLUR,
  private val _scrollIntoView: ClientScrollIntoViewParams? = null,
) {
  val scrollIntoView: ClientScrollIntoViewParams
    get() = _scrollIntoView ?: ClientScrollIntoViewParams()

  fun hasScrollIntoView(): Boolean = _scrollIntoView != null
}

class ClientPluginCall(
  val callbackId: String = "",
  val requestCase: RequestCase = RequestCase.REQUEST_NOT_SET,
  private val _routerPush: ClientRouterPushRequest? = null,
  private val _openUrl: ClientOpenUrlRequest? = null,
  private val _camera: ClientCameraParams? = null,
  private val _biometricAuth: ClientBiometricAuthRequest? = null,
  private val _timerSet: ClientTimerSetRequest? = null,
  private val _timerClear: ClientTimerClearRequest? = null,
  private val _httpFetch: ClientHttpFetchRequest? = null,
  private val _clipboard: ClientClipboardParams? = null,
  private val _dialog: ClientDialogParams? = null,
  private val _haptic: ClientHapticParams? = null,
  private val _share: ClientShareParams? = null,
  private val _focus: ClientFocusNodeParams? = null,
  private val _filePicker: ClientFilePickerRequest? = null,
  private val _nodeMethod: ClientNodeMethodRequest? = null,
  private val _setLocale: ClientSetLocaleParams? = null,
  private val _sseSubscribe: ClientSseSubscribeRequest? = null,
  private val _sseUnsubscribe: ClientSseUnsubscribeRequest? = null,
  private val _hostInvoke: ClientHostInvokeRequest? = null,
  private val _httpAbort: ClientHttpAbortRequest? = null,
  private val _routerReplace: ClientRouterReplaceRequest? = null,
  private val _routerUpdateLocation: ClientRouterUpdateLocationRequest? = null,
  private val _routerLocationSubscribe: ClientRouterLocationSubscribeRequest? = null,
  private val _routerLocationUnsubscribe: ClientRouterLocationUnsubscribeRequest? = null,
  private val _secureStorageSet: ClientSecureStorageSetRequest? = null,
  private val _secureStorageHas: ClientSecureStorageHasRequest? = null,
  private val _secureStorageRemove: ClientSecureStorageRemoveRequest? = null,
  private val _blobStat: ClientBlobStatRequest? = null,
  private val _blobRelease: ClientBlobReleaseRequest? = null,
  private val _blobUrl: ClientBlobUrlRequest? = null,
) {
  enum class RequestCase {
    ROUTER_PUSH,
    ROUTER_REPLACE,
    ROUTER_POP,
    ROUTER_RELOAD,
    ROUTER_UPDATE_LOCATION,
    ROUTER_LOCATION_SUBSCRIBE,
    ROUTER_LOCATION_UNSUBSCRIBE,
    SYSTEM_REFRESH,
    OPEN_URL,
    CAMERA,
    LOCATION,
    BIOMETRIC_AUTH,
    TIMER_SET,
    TIMER_CLEAR,
    HTTP_FETCH,
    CLIPBOARD,
    DIALOG,
    HAPTIC,
    SHARE,
    FOCUS,
    FILE_PICKER,
    NODE_METHOD,
    SET_LOCALE,
    SSE_SUBSCRIBE,
    SSE_UNSUBSCRIBE,
    HOST_INVOKE,
    HTTP_ABORT,
    SECURE_STORAGE_SET,
    SECURE_STORAGE_HAS,
    SECURE_STORAGE_REMOVE,
    BLOB_STAT,
    BLOB_RELEASE,
    BLOB_URL,
    HOST_EVENTS_SUBSCRIBE,
    REQUEST_NOT_SET,
  }

  val routerPush: ClientRouterPushRequest
    get() = _routerPush ?: ClientRouterPushRequest()

  val openUrl: ClientOpenUrlRequest
    get() = _openUrl ?: ClientOpenUrlRequest()

  val camera: ClientCameraParams
    get() = _camera ?: ClientCameraParams()

  val biometricAuth: ClientBiometricAuthRequest
    get() = _biometricAuth ?: ClientBiometricAuthRequest()

  val timerSet: ClientTimerSetRequest
    get() = _timerSet ?: ClientTimerSetRequest()

  val timerClear: ClientTimerClearRequest
    get() = _timerClear ?: ClientTimerClearRequest()

  val httpFetch: ClientHttpFetchRequest
    get() = _httpFetch ?: ClientHttpFetchRequest()

  val clipboard: ClientClipboardParams
    get() = _clipboard ?: ClientClipboardParams()

  val dialog: ClientDialogParams
    get() = _dialog ?: ClientDialogParams()

  val haptic: ClientHapticParams
    get() = _haptic ?: ClientHapticParams()

  val share: ClientShareParams
    get() = _share ?: ClientShareParams()

  val focus: ClientFocusNodeParams
    get() = _focus ?: ClientFocusNodeParams()

  val filePicker: ClientFilePickerRequest
    get() = _filePicker ?: ClientFilePickerRequest()

  val nodeMethod: ClientNodeMethodRequest
    get() = _nodeMethod ?: ClientNodeMethodRequest()

  val setLocale: ClientSetLocaleParams
    get() = _setLocale ?: ClientSetLocaleParams()

  val sseSubscribe: ClientSseSubscribeRequest
    get() = _sseSubscribe ?: ClientSseSubscribeRequest()

  val sseUnsubscribe: ClientSseUnsubscribeRequest
    get() = _sseUnsubscribe ?: ClientSseUnsubscribeRequest()

  val hostInvoke: ClientHostInvokeRequest
    get() = _hostInvoke ?: ClientHostInvokeRequest()

  val httpAbort: ClientHttpAbortRequest
    get() = _httpAbort ?: ClientHttpAbortRequest()

  val routerReplace: ClientRouterReplaceRequest
    get() = _routerReplace ?: ClientRouterReplaceRequest()

  val routerUpdateLocation: ClientRouterUpdateLocationRequest
    get() = _routerUpdateLocation ?: ClientRouterUpdateLocationRequest()

  val routerLocationSubscribe: ClientRouterLocationSubscribeRequest
    get() = _routerLocationSubscribe ?: ClientRouterLocationSubscribeRequest()

  val routerLocationUnsubscribe: ClientRouterLocationUnsubscribeRequest
    get() = _routerLocationUnsubscribe ?: ClientRouterLocationUnsubscribeRequest()

  val secureStorageSet: ClientSecureStorageSetRequest
    get() = _secureStorageSet ?: ClientSecureStorageSetRequest()

  val secureStorageHas: ClientSecureStorageHasRequest
    get() = _secureStorageHas ?: ClientSecureStorageHasRequest()

  val secureStorageRemove: ClientSecureStorageRemoveRequest
    get() = _secureStorageRemove ?: ClientSecureStorageRemoveRequest()

  val blobStat: ClientBlobStatRequest
    get() = _blobStat ?: ClientBlobStatRequest()

  val blobRelease: ClientBlobReleaseRequest
    get() = _blobRelease ?: ClientBlobReleaseRequest()

  val blobUrl: ClientBlobUrlRequest
    get() = _blobUrl ?: ClientBlobUrlRequest()

  companion object {
    val DEFAULT = ClientPluginCall()

    @JvmStatic
    fun parseFrom(bytes: ByteArray): ClientPluginCall {
      val buf = DirectJniBridge.nativeDecodePluginCall(bytes) ?: return DEFAULT
      return ClientProtocolDecoder.readPluginCall(UpbBinaryCursor(buf))
    }
  }
}

data class ClientScriptExecutionResponse(
  val result: String = "",
  val error: String = "",
  val pluginCallsList: List<ClientPluginCall> = emptyList(),
) {
  companion object {
    @JvmStatic
    fun parseFrom(bytes: ByteArray): ClientScriptExecutionResponse {
      if (bytes.isEmpty()) return ClientScriptExecutionResponse()
      val buf = DirectJniBridge.nativeDecodeScriptExecutionResponse(bytes)
      return ClientProtocolDecoder.decodeScriptExecutionResponseBuffer(buf)
    }
  }
}

data class ClientPickedFile(val uri: String, val name: String)

/**
 * Pure-Kotlin representation of `PluginResult` that serializes to UPB wire bytes via
 * `DirectJniBridge.nativeEncodePluginResult`.
 */
class ClientPluginResult
private constructor(val callbackId: String, private val cursorBytes: ByteArray) {
  fun toByteArray(): ByteArray =
    DirectJniBridge.nativeEncodePluginResult(cursorBytes) ?: ByteArray(0)

  companion object {
    const val PAYLOAD_ERROR = 2
    const val PAYLOAD_ACK = 3
    const val PAYLOAD_HTTP = 4
    const val PAYLOAD_CLIPBOARD_TEXT = 5
    const val PAYLOAD_MEDIA = 6
    const val PAYLOAD_POSITION = 7
    const val PAYLOAD_BIOMETRIC = 8
    const val PAYLOAD_FILES = 9
    const val PAYLOAD_TIMER_FIRED = 10
    const val PAYLOAD_HOST_INVOKE = 11

    fun error(callbackId: String, message: String): ClientPluginResult {
      val w = UpbBinaryWriter(64)
      w.writeString(callbackId)
      w.writeByte(PAYLOAD_ERROR)
      w.writeString(message)
      return ClientPluginResult(callbackId, w.toByteArray())
    }

    fun ack(callbackId: String, status: PluginAck.Status, detail: String = ""): ClientPluginResult {
      val w = UpbBinaryWriter(64)
      w.writeString(callbackId)
      w.writeByte(PAYLOAD_ACK)
      w.writeInt(status.number)
      w.writeString(detail)
      return ClientPluginResult(callbackId, w.toByteArray())
    }

    fun http(
      callbackId: String,
      status: Int,
      body: String,
      headers: Map<String, String> = emptyMap(),
    ): ClientPluginResult {
      val w = UpbBinaryWriter(128)
      w.writeString(callbackId)
      w.writeByte(PAYLOAD_HTTP)
      w.writeInt(status)
      w.writeString(body)
      w.writeInt(headers.size)
      for ((k, v) in headers) {
        w.writeString(k)
        w.writeString(v)
      }
      return ClientPluginResult(callbackId, w.toByteArray())
    }

    fun clipboardText(callbackId: String, text: String): ClientPluginResult {
      val w = UpbBinaryWriter(64)
      w.writeString(callbackId)
      w.writeByte(PAYLOAD_CLIPBOARD_TEXT)
      w.writeString(text)
      return ClientPluginResult(callbackId, w.toByteArray())
    }

    fun media(callbackId: String, uri: String): ClientPluginResult {
      val w = UpbBinaryWriter(64)
      w.writeString(callbackId)
      w.writeByte(PAYLOAD_MEDIA)
      w.writeString(uri)
      return ClientPluginResult(callbackId, w.toByteArray())
    }

    fun position(
      callbackId: String,
      latitude: Double,
      longitude: Double,
      accuracy: Double,
    ): ClientPluginResult {
      val w = UpbBinaryWriter(64)
      w.writeString(callbackId)
      w.writeByte(PAYLOAD_POSITION)
      w.writeDouble(latitude)
      w.writeDouble(longitude)
      w.writeDouble(accuracy)
      return ClientPluginResult(callbackId, w.toByteArray())
    }

    fun biometric(callbackId: String, status: String, method: String): ClientPluginResult {
      val w = UpbBinaryWriter(64)
      w.writeString(callbackId)
      w.writeByte(PAYLOAD_BIOMETRIC)
      w.writeString(status)
      w.writeString(method)
      return ClientPluginResult(callbackId, w.toByteArray())
    }

    fun files(callbackId: String, files: List<ClientPickedFile>): ClientPluginResult {
      val w = UpbBinaryWriter(128)
      w.writeString(callbackId)
      w.writeByte(PAYLOAD_FILES)
      w.writeInt(files.size)
      for (f in files) {
        w.writeString(f.uri)
        w.writeString(f.name)
      }
      return ClientPluginResult(callbackId, w.toByteArray())
    }

    fun timerFired(callbackId: String): ClientPluginResult {
      val w = UpbBinaryWriter(32)
      w.writeString(callbackId)
      w.writeByte(PAYLOAD_TIMER_FIRED)
      return ClientPluginResult(callbackId, w.toByteArray())
    }

    fun hostInvoke(
      callbackId: String,
      resultJson: String = "",
      handled: Boolean = true,
    ): ClientPluginResult {
      val w = UpbBinaryWriter(64)
      w.writeString(callbackId)
      w.writeByte(PAYLOAD_HOST_INVOKE)
      w.writeString(resultJson)
      w.writeBool(handled)
      return ClientPluginResult(callbackId, w.toByteArray())
    }
  }
}

class ClientLogEntryPayload(
  val level: String,
  val tag: String,
  val source: String,
  val message: String,
  private val _stack: String? = null,
) {
  val stack: String
    get() = _stack ?: ""

  fun hasStack(): Boolean = _stack != null
}

class ClientLogBatchPayload(
  private val rawBytes: ByteArray,
  val entriesList: List<ClientLogEntryPayload>,
) {
  val entriesCount: Int
    get() = entriesList.size

  fun getEntries(index: Int): ClientLogEntryPayload = entriesList[index]

  fun toByteArray(): ByteArray = rawBytes
}

// ============================================================================
// Binary Cursor Decoders
// ============================================================================

internal object ClientProtocolDecoder {
  fun readStringMap(c: UpbBinaryCursor): Map<String, String> {
    val count = c.readInt()
    if (count <= 0) return emptyMap()
    val map = LinkedHashMap<String, String>(count)
    for (i in 0 until count) {
      val k = c.readString()
      val v = c.readString()
      map[k] = v
    }
    return map
  }

  fun readLiteralValueMap(c: UpbBinaryCursor): Map<String, ClientLiteralValue> {
    val count = c.readInt()
    if (count <= 0) return emptyMap()
    val map = LinkedHashMap<String, ClientLiteralValue>(count)
    for (i in 0 until count) {
      val k = c.readString()
      val v = readLiteralValue(c)
      map[k] = v
    }
    return map
  }

  fun readStringList(c: UpbBinaryCursor): List<String> {
    val count = c.readInt()
    if (count <= 0) return emptyList()
    if (count > c.remaining / 4) {
      throw IllegalArgumentException("Cursor string list count exceeds remaining bytes")
    }
    val list = ArrayList<String>(count)
    for (i in 0 until count) {
      list.add(c.readString())
    }
    return list
  }

  fun readExpr(c: UpbBinaryCursor): ClientExpr {
    val rawBytes = c.readBytes()
    val kindTag = c.readByte()
    return when (kindTag) {
      1 -> {
        val constTag = c.readByte()
        val constant =
          when (constTag) {
            1 -> ClientExpr.Constant(constantKindCase = ClientExpr.ConstantKindCase.NULL_VALUE)
            2 ->
              ClientExpr.Constant(
                constantKindCase = ClientExpr.ConstantKindCase.BOOL_VALUE,
                boolValue = c.readBool(),
              )
            3 ->
              ClientExpr.Constant(
                constantKindCase = ClientExpr.ConstantKindCase.INT64_VALUE,
                int64Value = c.readLong(),
              )
            4 ->
              ClientExpr.Constant(
                constantKindCase = ClientExpr.ConstantKindCase.UINT64_VALUE,
                uint64Value = c.readLong(),
              )
            5 ->
              ClientExpr.Constant(
                constantKindCase = ClientExpr.ConstantKindCase.DOUBLE_VALUE,
                doubleValue = c.readDouble(),
              )
            6 ->
              ClientExpr.Constant(
                constantKindCase = ClientExpr.ConstantKindCase.STRING_VALUE,
                stringValue = c.readString(),
              )
            else -> ClientExpr.DEFAULT_CONSTANT
          }
        ClientExpr(
          exprKindCase = ClientExpr.ExprKindCase.CONST_EXPR,
          _constExpr = constant,
          rawBytes = rawBytes,
        )
      }
      2 -> {
        val name = c.readString()
        ClientExpr(
          exprKindCase = ClientExpr.ExprKindCase.IDENT_EXPR,
          _identExpr = ClientExpr.Ident(name),
          rawBytes = rawBytes,
        )
      }
      3 -> {
        val hasOperand = c.readBool()
        val operand = if (hasOperand) readExpr(c) else null
        val field = c.readString()
        val testOnly = c.readBool()
        ClientExpr(
          exprKindCase = ClientExpr.ExprKindCase.SELECT_EXPR,
          _selectExpr = ClientExpr.Select(operand, field, testOnly),
          rawBytes = rawBytes,
        )
      }
      4 -> {
        val hasTarget = c.readBool()
        val target = if (hasTarget) readExpr(c) else null
        val function = c.readString()
        val argCount = c.readInt()
        val args =
          if (argCount > 0) {
            ArrayList<ClientExpr>(argCount).apply { for (i in 0 until argCount) add(readExpr(c)) }
          } else {
            emptyList()
          }
        ClientExpr(
          exprKindCase = ClientExpr.ExprKindCase.CALL_EXPR,
          _callExpr = ClientExpr.Call(target, function, args),
          rawBytes = rawBytes,
        )
      }
      else -> ClientExpr(rawBytes = rawBytes)
    }
  }

  fun readNullableExpr(c: UpbBinaryCursor): ClientExpr? = if (c.readBool()) readExpr(c) else null

  fun readLiteralValue(c: UpbBinaryCursor): ClientLiteralValue {
    val hasString = c.readBool()
    val stringVal = if (hasString) c.readString() else null
    val hasDouble = c.readBool()
    val doubleVal = if (hasDouble) c.readDouble() else null
    val hasBool = c.readBool()
    val boolVal = if (hasBool) c.readBool() else null
    val hasInt = c.readBool()
    val intVal = if (hasInt) c.readLong() else null
    val hasList = c.readBool()
    val items =
      if (hasList) {
        val n = c.readInt()
        ArrayList<ClientLiteralValue>(n).apply { for (i in 0 until n) add(readLiteralValue(c)) }
      } else {
        null
      }
    val hasStruct = c.readBool()
    val fields =
      if (hasStruct) {
        val n = c.readInt()
        LinkedHashMap<String, ClientLiteralValue>(n).apply {
          for (i in 0 until n) {
            val k = c.readString()
            val v = readLiteralValue(c)
            put(k, v)
          }
        }
      } else {
        null
      }
    return ClientLiteralValue(
      _stringValue = stringVal,
      _doubleValue = doubleVal,
      _boolValue = boolVal,
      _intValue = intVal,
      _itemsList = items,
      _fieldsMap = fields,
    )
  }

  fun readCommandList(c: UpbBinaryCursor): List<ClientCommand> {
    val count = c.readInt()
    if (count <= 0) return emptyList()
    val out = ArrayList<ClientCommand>(count)
    for (i in 0 until count) out.add(readCommand(c))
    return out
  }

  fun readCommand(c: UpbBinaryCursor): ClientCommand {
    val typeNum = c.readInt()
    val type = CommandType.forNumber(typeNum) ?: CommandType.UNRECOGNIZED
    val payloadTag = c.readByte()
    val cmd =
      when (payloadTag) {
        1 -> {
          val key = c.readString()
          val value = if (c.readBool()) readLiteralValue(c) else null
          val valueExpr = readNullableExpr(c)
          val keyExpr = readNullableExpr(c)
          ClientCommand(
            type = type,
            _setStateParams = ClientSetStateParams(key, value, valueExpr, keyExpr),
          )
        }
        2 -> {
          val key = c.readString()
          ClientCommand(type = type, _toggleStateParams = ClientToggleStateParams(key))
        }
        3 -> {
          val screenId = c.readString()
          val screenIdExpr = readNullableExpr(c)
          val replace = c.readBool()
          val historyDelta = c.readInt()
          val prefetchStrategy =
            PrefetchStrategy.forNumber(c.readInt())
              ?: PrefetchStrategy.PREFETCH_STRATEGY_UNSPECIFIED
          val transition =
            ScreenTransition.forNumber(c.readInt())
              ?: ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED
          ClientCommand(
            type = type,
            _navigateParams =
              ClientNavigateParams(
                screenId = screenId,
                _screenIdExpr = screenIdExpr,
                replace = replace,
                historyDelta = historyDelta,
                prefetchStrategy = prefetchStrategy,
                transition = transition,
              ),
          )
        }
        4 -> {
          val delayMs = c.readInt()
          val inner = if (c.readBool()) readCommand(c) else null
          val delayMsExpr = readNullableExpr(c)
          ClientCommand(
            type = type,
            _delayedCommandParams = ClientDelayedCommandParams(delayMs, inner, delayMsExpr),
          )
        }
        5 -> {
          val cmds = readCommandList(c)
          val onSuccess = readCommandList(c)
          val onError = readCommandList(c)
          val errorStateKey = c.readString()
          ClientCommand(
            type = type,
            _parallelCommandParams =
              ClientParallelCommandParams(cmds, onSuccess, onError, errorStateKey),
          )
        }
        6 -> {
          val url = c.readString()
          val paramsMap = readLiteralValueMap(c)
          val targetStateKey = c.readString()
          val onSuccess = readCommandList(c)
          val onError = readCommandList(c)
          val errorStateKey = c.readString()
          val optimistic = readNullableExpr(c)
          val rollbackOnError = c.readBool()
          val rollbackId = c.readString()
          val targetBinding = c.readString()
          val encType = FormEncType.forNumber(c.readInt()) ?: FormEncType.FORM_ENC_TYPE_UNSPECIFIED
          val mobileTransport = c.readInt()
          val grpcPath = c.readString()
          val endpointOrigin = c.readString()
          val timeoutMs = c.readInt()
          val responseMode = c.readInt()
          val method = c.readInt()
          val urlExpr = readNullableExpr(c)
          val paramsExpr = readNullableExpr(c)
          val headersExpr = readNullableExpr(c)
          val bodyExpr = readNullableExpr(c)
          val responseBinding = c.readString()
          val httpErrorsSucceed = c.readBool()
          val responseAsText = c.readBool()
          val auth = c.readInt()
          ClientCommand(
            type = type,
            _serverActionParams =
              ClientServerActionParams(
                url = url,
                paramsMap = paramsMap,
                targetStateKey = targetStateKey,
                onSuccessList = onSuccess,
                onErrorList = onError,
                errorStateKey = errorStateKey,
                _optimisticState = optimistic,
                rollbackOnError = rollbackOnError,
                rollbackId = rollbackId,
                targetBinding = targetBinding,
                encType = encType,
                mobileTransport = mobileTransport,
                grpcPath = grpcPath,
                endpointOrigin = endpointOrigin,
                timeoutMs = timeoutMs,
                responseMode = responseMode,
                method = method,
                urlExpr = urlExpr,
                paramsExpr = paramsExpr,
                headersExpr = headersExpr,
                bodyExpr = bodyExpr,
                responseBinding = responseBinding,
                httpErrorsSucceed = httpErrorsSucceed,
                responseAsText = responseAsText,
                auth = auth,
              ),
          )
        }
        7 -> {
          val resourceId = c.readString()
          val url = c.readString()
          val forceRefetch = c.readBool()
          val urlExpr = readNullableExpr(c)
          val targetBinding = c.readString()
          val onSuccess = readCommandList(c)
          val onError = readCommandList(c)
          val errorStateKey = c.readString()
          ClientCommand(
            type = type,
            _fetchResourceParams =
              ClientFetchResourceParams(
                resourceId,
                url,
                forceRefetch,
                urlExpr,
                targetBinding,
                onSuccess,
                onError,
                errorStateKey,
              ),
          )
        }
        8 -> {
          val tagPattern = c.readString()
          val tagPatternExpr = readNullableExpr(c)
          ClientCommand(
            type = type,
            _invalidateResourcesParams = ClientInvalidateResourcesParams(tagPattern, tagPatternExpr),
          )
        }
        9 -> {
          ClientCommand(type = type, _focusNodeParams = readFocusNodeParams(c))
        }
        10 -> {
          val targetNodeId = c.readString()
          val targetNodeIdExpr = readNullableExpr(c)
          ClientCommand(
            type = type,
            _blurNodeParams = ClientBlurNodeParams(targetNodeId, targetNodeIdExpr),
          )
        }
        11 -> {
          ClientCommand(type = type, _scrollIntoViewParams = readScrollIntoViewParams(c))
        }
        12 -> {
          ClientCommand(type = type, _scrollNodeParams = readScrollNodeParams(c))
        }
        13 -> {
          val targetNodeId = c.readString()
          val cmdEnum = MediaCommand.forNumber(c.readInt()) ?: MediaCommand.UNRECOGNIZED
          val seekTimeSeconds = c.readFloat()
          val muted = c.readBool()
          val volume = c.readFloat()
          val playbackRate = c.readFloat()
          val targetNodeIdExpr = readNullableExpr(c)
          val seekTimeSecondsExpr = readNullableExpr(c)
          val mutedExpr = readNullableExpr(c)
          val volumeExpr = readNullableExpr(c)
          val playbackRateExpr = readNullableExpr(c)
          ClientCommand(
            type = type,
            _mediaControlParams =
              ClientMediaControlParams(
                targetNodeId,
                cmdEnum,
                seekTimeSeconds,
                muted,
                volume,
                playbackRate,
                targetNodeIdExpr,
                seekTimeSecondsExpr,
                mutedExpr,
                volumeExpr,
                playbackRateExpr,
              ),
          )
        }
        14 -> {
          ClientCommand(type = type, _dialogParams = readDialogParams(c))
        }
        15 -> {
          val targetNodeId = c.readString()
          val className = c.readString()
          val toggle = if (c.readBool()) c.readBool() else null
          val targetNodeIdExpr = readNullableExpr(c)
          val classNameExpr = readNullableExpr(c)
          ClientCommand(
            type = type,
            _toggleClassParams =
              ClientToggleClassParams(
                targetNodeId,
                className,
                toggle,
                targetNodeIdExpr,
                classNameExpr,
              ),
          )
        }
        16 -> {
          val title = c.readString()
          val titleExpr = readNullableExpr(c)
          ClientCommand(type = type, _setMetadataParams = ClientSetMetadataParams(title, titleExpr))
        }
        17 -> {
          ClientCommand(type = type, _hapticParams = readHapticParams(c))
        }
        18 -> {
          ClientCommand(type = type, _clipboardParams = readClipboardParams(c))
        }
        19 -> {
          ClientCommand(type = type, _shareParams = readShareParams(c))
        }
        20 -> {
          ClientCommand(type = type, _cameraParams = readCameraParams(c))
        }
        21 -> {
          val formNodeId = c.readString()
          val targetBinding = c.readString()
          val targetStateKey = c.readString()
          ClientCommand(
            type = type,
            _serializeFormParams =
              ClientSerializeFormParams(formNodeId, targetBinding, targetStateKey),
          )
        }
        22 -> {
          val cmds = readCommandList(c)
          ClientCommand(type = type, _batchParams = ClientBatchParams(cmds))
        }
        23 -> {
          ClientCommand(type = type, _setLocaleParams = readSetLocaleParams(c))
        }
        24 -> {
          ClientCommand(
            type = type,
            _patchEntitiesParams = ClientPatchEntitiesParams(c.readBytes()),
          )
        }
        25 -> {
          ClientCommand(type = type, _invokeHostFunctionParams = readInvokeHostFunctionParams(c))
        }
        26 -> {
          // `cursor_codec::write_command`: nullable condition, then both lists.
          val condition = readNullableExpr(c)
          val thenCommands = readCommandList(c)
          val elseCommands = readCommandList(c)
          ClientCommand(
            type = type,
            _conditionalParams = ClientConditionalParams(condition, thenCommands, elseCommands),
          )
        }
        27 -> {
          // `cursor_codec::write_command`: id, nullable id expr, interval, nullable interval
          // expr, repeat, commands.
          val timerId = c.readString()
          val timerIdExpr = readNullableExpr(c)
          val intervalMs = c.readInt()
          val intervalMsExpr = readNullableExpr(c)
          val repeat = c.readBool()
          val commands = readCommandList(c)
          ClientCommand(
            type = type,
            _setTimerParams =
              ClientSetTimerParams(
                timerId,
                timerIdExpr,
                intervalMs,
                intervalMsExpr,
                repeat,
                commands,
              ),
          )
        }
        28 -> {
          val timerId = c.readString()
          val timerIdExpr = readNullableExpr(c)
          ClientCommand(
            type = type,
            _cancelTimerParams = ClientCancelTimerParams(timerId, timerIdExpr),
          )
        }
        29 -> {
          // `cursor_codec::write_command`: nullable list expr, item, index, commands.
          val listExpr = readNullableExpr(c)
          val itemBinding = c.readString()
          val indexBinding = c.readString()
          val commands = readCommandList(c)
          ClientCommand(
            type = type,
            _forEachParams = ClientForEachParams(listExpr, itemBinding, indexBinding, commands),
          )
        }
        30 -> {
          // `cursor_codec::write_command`: i32 count, per binding name and nullable expr,
          // then commands.
          val count = c.readInt()
          val bindings = ArrayList<ClientLetBinding>(count.coerceAtLeast(0))
          repeat(count) {
            val name = c.readString()
            bindings.add(ClientLetBinding(name, readNullableExpr(c)))
          }
          val commands = readCommandList(c)
          ClientCommand(type = type, _letParams = ClientLetParams(bindings, commands))
        }
        31 -> {
          // `cursor_codec::write_command`: i32 op, str account_id, nullable account_id_expr,
          // str login_hint, on_success commands, on_error commands.
          val op = AuthParams.Op.forNumber(c.readInt()) ?: AuthParams.Op.UNRECOGNIZED
          val accountId = c.readString()
          val accountIdExpr = readNullableExpr(c)
          val loginHint = c.readString()
          val onSuccess = readCommandList(c)
          val onError = readCommandList(c)
          ClientCommand(
            type = type,
            _authParams =
              ClientAuthParams(
                op = op,
                accountId = accountId,
                _accountIdExpr = accountIdExpr,
                loginHint = loginHint,
                onSuccessList = onSuccess,
                onErrorList = onError,
              ),
          )
        }
        32 -> {
          // `cursor_codec::write_command`: i32 op, on_success commands, on_error commands.
          val op =
            NotificationsParams.Op.forNumber(c.readInt()) ?: NotificationsParams.Op.UNRECOGNIZED
          val onSuccess = readCommandList(c)
          val onError = readCommandList(c)
          ClientCommand(
            type = type,
            _notificationsParams =
              ClientNotificationsParams(op = op, onSuccessList = onSuccess, onErrorList = onError),
          )
        }
        else -> ClientCommand(type = type)
      }
    cmd.once = c.readBool()
    cmd.onceKey = readNullableExpr(c)
    return cmd
  }

  fun readSetLocaleParams(c: UpbBinaryCursor): ClientSetLocaleParams {
    val locale = c.readString()
    val localeExpr = readNullableExpr(c)
    return ClientSetLocaleParams(locale, localeExpr)
  }

  fun readFocusNodeParams(c: UpbBinaryCursor): ClientFocusNodeParams {
    val targetNodeId = c.readString()
    val selectAll = c.readBool()
    val targetNodeIdExpr = readNullableExpr(c)
    return ClientFocusNodeParams(targetNodeId, selectAll, targetNodeIdExpr)
  }

  fun readScrollIntoViewParams(c: UpbBinaryCursor): ClientScrollIntoViewParams {
    val targetNodeId = c.readString()
    val animated = c.readBool()
    val alignBlock = c.readString()
    val targetNodeIdExpr = readNullableExpr(c)
    return ClientScrollIntoViewParams(targetNodeId, animated, alignBlock, targetNodeIdExpr)
  }

  fun readScrollNodeParams(c: UpbBinaryCursor): ClientScrollNodeParams {
    val targetNodeId = c.readString()
    val x = c.readFloat()
    val y = c.readFloat()
    val deltaX = c.readFloat()
    val deltaY = c.readFloat()
    val relative = c.readBool()
    val animated = c.readBool()
    val itemIndex = if (c.readBool()) c.readInt() else null
    val itemIndexExpr = readNullableExpr(c)
    val align = c.readString()
    val autoAdvanceIntervalMs = c.readInt()
    val autoAdvanceLoop = c.readBool()
    val autoAdvanceCancelOnInteraction = c.readBool()
    val durationMs = if (c.readBool()) c.readInt() else null
    val targetNodeIdExpr = readNullableExpr(c)
    val xExpr = readNullableExpr(c)
    val yExpr = readNullableExpr(c)
    return ClientScrollNodeParams(
      targetNodeId,
      x,
      y,
      deltaX,
      deltaY,
      relative,
      animated,
      itemIndex = itemIndex,
      itemIndexExpr = itemIndexExpr,
      align = align,
      autoAdvanceIntervalMs = autoAdvanceIntervalMs,
      autoAdvanceLoop = autoAdvanceLoop,
      autoAdvanceCancelOnInteraction = autoAdvanceCancelOnInteraction,
      durationMs = durationMs,
      targetNodeIdExpr = targetNodeIdExpr,
      xExpr = xExpr,
      yExpr = yExpr,
    )
  }

  fun readDialogParams(c: UpbBinaryCursor): ClientDialogParams {
    val dialogType =
      if (c.readBool()) {
        DialogParams.DialogType.forNumber(c.readInt()) ?: DialogParams.DialogType.UNRECOGNIZED
      } else {
        null
      }
    val targetNodeId = c.readString()
    val open = c.readBool()
    val modal = c.readBool()
    val message = c.readString()
    val title = c.readString()
    val targetStateKey = c.readString()
    val targetBinding = c.readString()
    val confirmLabel = c.readString()
    val cancelLabel = c.readString()
    val onConfirm = readCommandList(c)
    val onCancel = readCommandList(c)
    val presentation = c.readInt()
    val messageExpr = readNullableExpr(c)
    val titleExpr = readNullableExpr(c)
    return ClientDialogParams(
      _dialogType = dialogType,
      targetNodeId = targetNodeId,
      open = open,
      modal = modal,
      message = message,
      title = title,
      targetStateKey = targetStateKey,
      targetBinding = targetBinding,
      confirmLabel = confirmLabel,
      cancelLabel = cancelLabel,
      onConfirmList = onConfirm,
      onCancelList = onCancel,
      presentation = presentation,
      messageExpr = messageExpr,
      titleExpr = titleExpr,
    )
  }

  fun readHapticParams(c: UpbBinaryCursor): ClientHapticParams {
    val pattern = HapticPattern.forNumber(c.readInt()) ?: HapticPattern.UNRECOGNIZED
    val durationMs = c.readInt()
    val intensity = c.readFloat()
    return ClientHapticParams(pattern, durationMs, intensity)
  }

  fun readClipboardParams(c: UpbBinaryCursor): ClientClipboardParams {
    val action =
      ClipboardParams.Action.forNumber(c.readInt()) ?: ClipboardParams.Action.UNRECOGNIZED
    val text = c.readString()
    val targetStateKey = c.readString()
    val targetBinding = c.readString()
    val textExpr = readNullableExpr(c)
    val onSuccess = readCommandList(c)
    val onError = readCommandList(c)
    val errorStateKey = c.readString()
    return ClientClipboardParams(
      action,
      text,
      targetStateKey,
      targetBinding,
      textExpr,
      onSuccess,
      onError,
      errorStateKey,
    )
  }

  fun readShareFile(c: UpbBinaryCursor): ClientShareFile {
    return ClientShareFile(
      filename = c.readString(),
      mimeType = c.readString(),
      data = c.readBytes(),
      url = c.readString(),
      filenameExpr = readNullableExpr(c),
      mimeTypeExpr = readNullableExpr(c),
      dataExpr = readNullableExpr(c),
      urlExpr = readNullableExpr(c),
    )
  }

  fun readShareParams(c: UpbBinaryCursor): ClientShareParams {
    val title = c.readString()
    val text = c.readString()
    val url = c.readString()
    val dialogTitle = c.readString()
    val titleExpr = readNullableExpr(c)
    val textExpr = readNullableExpr(c)
    val urlExpr = readNullableExpr(c)
    val dialogTitleExpr = readNullableExpr(c)
    val fileCount = c.readInt().coerceAtLeast(0)
    val files = if (fileCount == 0) emptyList() else List(fileCount) { readShareFile(c) }
    val blobId = c.readString()
    return ClientShareParams(
      title = title,
      text = text,
      url = url,
      dialogTitle = dialogTitle,
      titleExpr = titleExpr,
      textExpr = textExpr,
      urlExpr = urlExpr,
      dialogTitleExpr = dialogTitleExpr,
      filesList = files,
      blobId = blobId,
    )
  }

  fun readCameraParams(c: UpbBinaryCursor): ClientCameraParams {
    val action = CameraParams.Action.forNumber(c.readInt()) ?: CameraParams.Action.UNRECOGNIZED
    val targetStateKey = c.readString()
    val facing = CameraParams.Facing.forNumber(c.readInt()) ?: CameraParams.Facing.UNRECOGNIZED
    val quality = c.readFloat()
    val allowEditing = c.readBool()
    val targetBinding = c.readString()
    val onSuccess = readCommandList(c)
    val onError = readCommandList(c)
    val errorStateKey = c.readString()
    return ClientCameraParams(
      action = action,
      targetStateKey = targetStateKey,
      facing = facing,
      quality = quality,
      allowEditing = allowEditing,
      targetBinding = targetBinding,
      onSuccessList = onSuccess,
      onErrorList = onError,
      errorStateKey = errorStateKey,
    )
  }

  /** `cursor_codec::write_invoke_host_function_params`. */
  fun readInvokeHostFunctionParams(c: UpbBinaryCursor): ClientInvokeHostFunctionParams {
    val functionId = c.readString()
    val instanceId = c.readString()
    val argCount = c.readInt()
    val args = LinkedHashMap<String, ClientExpr>(maxOf(argCount, 0))
    for (i in 0 until argCount) {
      val key = c.readString()
      args[key] = readExpr(c)
    }
    val payload = c.readBytes()
    val payloadType = c.readString()
    val passEvent = c.readBool()
    return ClientInvokeHostFunctionParams(
      functionId,
      instanceId,
      args,
      payload,
      payloadType,
      passEvent,
    )
  }

  fun readAction(c: UpbBinaryCursor): ClientAction {
    val trigger = c.readString()
    val scriptPayload = c.readString()
    val commands = readCommandList(c)
    val debounceMs = c.readInt()
    val throttleMs = c.readInt()
    val commandsRef = readNullableExpr(c)
    val rowScope = c.readBytes()
    val once = c.readBool()
    val intersectionRatio = c.readFloat()
    val intersectionDirection = c.readInt()
    val dwellMs = c.readInt()
    val exitRatio = c.readFloat()
    val onceKey = readNullableExpr(c)
    val visibilityGroup = c.readString()
    return ClientAction(
      trigger = trigger,
      scriptPayload = scriptPayload,
      commandsList = commands,
      debounceMs = debounceMs,
      throttleMs = throttleMs,
      commandsRef = commandsRef,
      rowScope = if (rowScope.isEmpty()) ClientRowScope.NONE else ClientRowScope(rowScope),
      once = once,
      intersectionRatio = intersectionRatio,
      intersectionDirection = intersectionDirection,
      dwellMs = dwellMs,
      intersectionExitRatio = if (exitRatio < 0f) null else exitRatio,
      onceKey = onceKey,
      visibilityGroup = visibilityGroup,
    )
  }

  fun decodeActionsBuffer(bytes: ByteArray?): List<ClientAction> {
    if (bytes == null || bytes.isEmpty()) return emptyList()
    val c = UpbBinaryCursor(bytes)
    val count = c.readInt()
    if (count <= 0) return emptyList()
    val out = ArrayList<ClientAction>(count)
    for (i in 0 until count) {
      out.add(readAction(c))
    }
    return out
  }

  fun decodeStateBindingsBuffer(bytes: ByteArray?): List<ClientStateBinding> {
    if (bytes == null || bytes.isEmpty()) return emptyList()
    val c = UpbBinaryCursor(bytes)
    val count = c.readInt()
    if (count <= 0) return emptyList()
    val out = ArrayList<ClientStateBinding>(count)
    for (i in 0 until count) {
      val key = c.readString()
      val ast = readNullableExpr(c)
      out.add(ClientStateBinding(key, ast))
    }
    return out
  }

  fun decodeValidationRulesCelConditions(bytes: ByteArray?): List<ClientExpr?> {
    if (bytes == null || bytes.isEmpty()) return emptyList()
    val c = UpbBinaryCursor(bytes)
    val count = c.readInt()
    if (count <= 0) return emptyList()
    val out = ArrayList<ClientExpr?>(count)
    for (i in 0 until count) {
      out.add(readNullableExpr(c))
    }
    return out
  }

  fun readSvgElement(c: UpbBinaryCursor): ClientSvgElement {
    val type = SvgElementType.forNumber(c.readInt()) ?: SvgElementType.SVG_ELEMENT_TYPE_UNSPECIFIED
    val viewBox = c.readString()
    val preserveAspectRatio = c.readString()
    val needsAe2dAttributes = c.readBool()
    val x = readNullableExpr(c)
    val y = readNullableExpr(c)
    val width = readNullableExpr(c)
    val height = readNullableExpr(c)
    val rx = readNullableExpr(c)
    val ry = readNullableExpr(c)
    val cx = readNullableExpr(c)
    val cy = readNullableExpr(c)
    val r = readNullableExpr(c)
    val x1 = readNullableExpr(c)
    val y1 = readNullableExpr(c)
    val x2 = readNullableExpr(c)
    val y2 = readNullableExpr(c)
    val d = readNullableExpr(c)
    val fill = readNullableExpr(c)
    val stroke = readNullableExpr(c)
    val strokeWidth = readNullableExpr(c)
    val hitRegionCount = c.readInt()
    val hitRegions =
      if (hitRegionCount > 0) {
        ArrayList<ClientSvgHitRegion>(hitRegionCount).apply {
          for (i in 0 until hitRegionCount) {
            val id = c.readString()
            val kind = c.readString()
            val label = c.readString()
            val x = c.readFloat()
            val y = c.readFloat()
            val width = c.readFloat()
            val height = c.readFloat()
            val callback = c.readString()
            val tooltip = c.readString()
            val strokeSlop = c.readFloat()
            val polygonCount = c.readInt()
            val polygon = FloatArray(polygonCount.coerceAtLeast(0)) { c.readFloat() }
            val fromId = c.readString()
            val toId = c.readString()
            add(
              ClientSvgHitRegion(
                id = id,
                kind = kind,
                label = label,
                x = x,
                y = y,
                width = width,
                height = height,
                callback = callback,
                tooltip = tooltip,
                polygon = polygon,
                strokeSlop = strokeSlop,
                fromId = fromId,
                toId = toId,
              )
            )
          }
        }
      } else {
        emptyList()
      }
    val childCount = c.readInt()
    val children =
      if (childCount > 0) {
        ArrayList<ClientSvgElement>(childCount).apply {
          for (i in 0 until childCount) add(readSvgElement(c))
        }
      } else {
        emptyList()
      }
    return ClientSvgElement(
      type = type,
      viewBox = viewBox,
      preserveAspectRatio = preserveAspectRatio,
      _x = x,
      _y = y,
      _width = width,
      _height = height,
      _rx = rx,
      _ry = ry,
      _cx = cx,
      _cy = cy,
      _r = r,
      _x1 = x1,
      _y1 = y1,
      _x2 = x2,
      _y2 = y2,
      _d = d,
      _fill = fill,
      _stroke = stroke,
      _strokeWidth = strokeWidth,
      hitRegions = hitRegions,
      childrenList = children,
      needsAe2dAttributes = needsAe2dAttributes,
    )
  }

  fun decodeSvgElementBuffer(bytes: ByteArray?): ClientSvgElement? {
    if (bytes == null || bytes.isEmpty()) return null
    val c = UpbBinaryCursor(bytes)
    return readSvgElement(c)
  }

  fun decodeCanvasCommandsBuffer(bytes: ByteArray?): List<ClientCanvasCommand> {
    if (bytes == null || bytes.isEmpty()) return emptyList()
    val c = UpbBinaryCursor(bytes)
    val count = c.readInt()
    if (count <= 0) return emptyList()
    val out = ArrayList<ClientCanvasCommand>(count)
    for (i in 0 until count) {
      val opTag = c.readByte()
      val cmd =
        when (opTag) {
          1 ->
            ClientCanvasCommand(
              opCase = ClientCanvasCommand.OpCase.STROKE_STYLE,
              strokeStyle = ClientCanvasCommand.StrokeStyle(c.readString(), c.readFloat()),
            )
          2 ->
            ClientCanvasCommand(
              opCase = ClientCanvasCommand.OpCase.FILL_STYLE,
              fillStyle = ClientCanvasCommand.FillStyle(c.readString()),
            )
          3 -> ClientCanvasCommand(opCase = ClientCanvasCommand.OpCase.BEGIN_PATH)
          4 ->
            ClientCanvasCommand(
              opCase = ClientCanvasCommand.OpCase.MOVE_TO,
              moveTo = ClientCanvasCommand.PointOp(c.readFloat(), c.readFloat()),
            )
          5 ->
            ClientCanvasCommand(
              opCase = ClientCanvasCommand.OpCase.LINE_TO,
              lineTo = ClientCanvasCommand.PointOp(c.readFloat(), c.readFloat()),
            )
          6 ->
            ClientCanvasCommand(
              opCase = ClientCanvasCommand.OpCase.DRAW_RECT,
              drawRect =
                ClientCanvasCommand.RectOp(
                  c.readFloat(),
                  c.readFloat(),
                  c.readFloat(),
                  c.readFloat(),
                ),
            )
          7 ->
            ClientCanvasCommand(
              opCase = ClientCanvasCommand.OpCase.CUBIC_TO,
              cubicTo =
                ClientCanvasCommand.CubicOp(
                  c.readFloat(),
                  c.readFloat(),
                  c.readFloat(),
                  c.readFloat(),
                  c.readFloat(),
                  c.readFloat(),
                ),
            )
          8 -> ClientCanvasCommand(opCase = ClientCanvasCommand.OpCase.STROKE)
          9 -> ClientCanvasCommand(opCase = ClientCanvasCommand.OpCase.FILL)
          else -> ClientCanvasCommand()
        }
      out.add(cmd)
    }
    return out
  }

  fun decodeNavigationPayloadBuffer(bytes: ByteArray?): ClientNavigationPayload {
    if (bytes == null || bytes.isEmpty()) return ClientNavigationPayload()
    val c = UpbBinaryCursor(bytes)
    val count = c.readInt()
    if (count <= 0) return ClientNavigationPayload()
    val list = ArrayList<ClientNavigationCommand>(count)
    for (i in 0 until count) {
      val type = c.readString()
      val path = c.readString()
      val paramsMap = readStringMap(c)
      val transition =
        ScreenTransition.forNumber(c.readInt()) ?: ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED
      val layoutBytes = c.readBytes()
      list.add(ClientNavigationCommand(type, path, paramsMap, transition, layoutBytes))
    }
    return ClientNavigationPayload(list)
  }

  fun decodeStateDeltaBuffer(bytes: ByteArray?): ClientStateDelta {
    if (bytes == null || bytes.isEmpty()) return ClientStateDelta()
    val c = UpbBinaryCursor(bytes)
    val baseVersion = c.readString()
    val targetVersion = c.readString()
    val count = c.readInt()
    if (count <= 0) return ClientStateDelta(baseVersion, targetVersion)
    val ops = ArrayList<ClientStatePatchOperation>(count)
    for (i in 0 until count) {
      val op = PatchOpType.forNumber(c.readInt()) ?: PatchOpType.UNRECOGNIZED
      val path = c.readString()
      val statePath = c.readNullableString()
      val sessionPath = c.readNullableString()
      val storagePath = c.readNullableString()
      val entityId = c.readNullableString()
      val setId = c.readNullableString()
      val fromPath = c.readString()
      val value = if (c.readBool()) readLiteralValue(c) else null
      val rawValueJson = c.readBytes()
      ops.add(
        ClientStatePatchOperation(
          op = op,
          path = path,
          _statePath = statePath,
          _sessionPath = sessionPath,
          _storagePath = storagePath,
          _entityId = entityId,
          _setId = setId,
          fromPath = fromPath,
          _value = value,
          rawValueJson = rawValueJson,
        )
      )
    }
    return ClientStateDelta(baseVersion, targetVersion, ops)
  }

  fun readPluginCall(c: UpbBinaryCursor): ClientPluginCall {
    val callbackId = c.readString()
    val reqTag = c.readByte()
    return when (reqTag) {
      2 -> {
        val path = c.readString()
        val transition =
          ScreenTransition.forNumber(c.readInt()) ?: ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.ROUTER_PUSH,
          _routerPush = ClientRouterPushRequest(path, transition),
        )
      }
      3 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.ROUTER_POP,
        )
      4 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.ROUTER_RELOAD,
        )
      5 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.SYSTEM_REFRESH,
        )
      6 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.OPEN_URL,
          _openUrl = ClientOpenUrlRequest(c.readString()),
        )
      7 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.CAMERA,
          _camera = readCameraParams(c),
        )
      8 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.LOCATION,
        )
      9 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.BIOMETRIC_AUTH,
          _biometricAuth = ClientBiometricAuthRequest(c.readString()),
        )
      10 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.TIMER_SET,
          _timerSet = ClientTimerSetRequest(c.readLong()),
        )
      11 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.TIMER_CLEAR,
          _timerClear = ClientTimerClearRequest(c.readString()),
        )
      12 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.HTTP_FETCH,
          _httpFetch =
            ClientHttpFetchRequest(
              url = c.readString(),
              method = c.readString(),
              headersMap = readStringMap(c),
              body = c.readString(),
              timeoutMs = c.readInt(),
              maxBytes = c.readInt(),
              requestId = c.readString(),
              cacheMode = c.readString(),
              secretHeadersList =
                run {
                  val n = c.readInt()
                  if (n < 0) {
                    throw IllegalArgumentException("Cursor secret headers count is negative")
                  }
                  if (n == 0) emptyList()
                  else {
                    if (n > c.remaining / 12) {
                      throw IllegalArgumentException(
                        "Cursor secret headers count exceeds remaining bytes"
                      )
                    }
                    List(n) {
                      ClientSecretHeaderRef(
                        headerName = c.readString(),
                        secretKey = c.readString(),
                        prefix = c.readString(),
                      )
                    }
                  }
                },
              responseType = c.readString(),
              bodyBlobId = c.readString(),
              bodyMultipartList =
                run {
                  val n = c.readInt()
                  if (n < 0) {
                    throw IllegalArgumentException("Cursor multipart parts count is negative")
                  }
                  if (n == 0) emptyList()
                  else {
                    if (n > c.remaining / 16) {
                      throw IllegalArgumentException(
                        "Cursor multipart parts count exceeds remaining bytes"
                      )
                    }
                    List(n) {
                      ClientMultipartPart(
                        name = c.readString(),
                        value = c.readString(),
                        blobId = c.readString(),
                        filename = c.readString(),
                      )
                    }
                  }
                },
              bodyBlobSubstitutionsList =
                run {
                  val n = c.readInt()
                  if (n < 0) {
                    throw IllegalArgumentException("Cursor blob substitutions count is negative")
                  }
                  if (n == 0) emptyList()
                  else {
                    if (n > c.remaining / 12) {
                      throw IllegalArgumentException(
                        "Cursor blob substitutions count exceeds remaining bytes"
                      )
                    }
                    List(n) {
                      ClientBlobSubstitution(
                        placeholder = c.readString(),
                        blobId = c.readString(),
                        encoding = c.readString(),
                      )
                    }
                  }
                },
            ),
        )
      13 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.CLIPBOARD,
          _clipboard = readClipboardParams(c),
        )
      14 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.DIALOG,
          _dialog = readDialogParams(c),
        )
      15 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.HAPTIC,
          _haptic = readHapticParams(c),
        )
      16 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.SHARE,
          _share = readShareParams(c),
        )
      17 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.FOCUS,
          _focus = readFocusNodeParams(c),
        )
      18 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.FILE_PICKER,
          _filePicker =
            ClientFilePickerRequest(
              mimeTypesList = readStringList(c),
              multiple = c.readBool(),
              returnHandles = c.readBool(),
            ),
        )
      19 -> {
        val targetNodeId = c.readString()
        val method =
          NodeMethodRequest.Method.forNumber(c.readInt()) ?: NodeMethodRequest.Method.UNRECOGNIZED
        val scrollIntoView = if (c.readBool()) readScrollIntoViewParams(c) else null
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.NODE_METHOD,
          _nodeMethod = ClientNodeMethodRequest(targetNodeId, method, scrollIntoView),
        )
      }
      20 -> {
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.SET_LOCALE,
          _setLocale = readSetLocaleParams(c),
        )
      }
      21 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.SSE_SUBSCRIBE,
          _sseSubscribe =
            ClientSseSubscribeRequest(
              subscriptionId = c.readString(),
              channelsList = readStringList(c),
              endpoint = c.readString(),
              noReconnect = c.readBool(),
            ),
        )
      22 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.SSE_UNSUBSCRIBE,
          _sseUnsubscribe = ClientSseUnsubscribeRequest(subscriptionId = c.readString()),
        )
      23 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.HOST_INVOKE,
          _hostInvoke =
            ClientHostInvokeRequest(functionId = c.readString(), argsJson = c.readString()),
        )
      24 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.HTTP_ABORT,
          _httpAbort = ClientHttpAbortRequest(requestId = c.readString()),
        )
      25 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.ROUTER_REPLACE,
          _routerReplace =
            ClientRouterReplaceRequest(
              path = c.readString(),
              transition =
                ScreenTransition.forNumber(c.readInt())
                  ?: ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED,
            ),
        )
      26 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.ROUTER_UPDATE_LOCATION,
          _routerUpdateLocation =
            ClientRouterUpdateLocationRequest(
              search = c.readString(),
              hash = c.readString(),
              stateJson = c.readString(),
              hasTitle = c.readBool(),
              title = c.readString(),
              replace = c.readBool(),
            ),
        )
      27 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.ROUTER_LOCATION_SUBSCRIBE,
          _routerLocationSubscribe =
            ClientRouterLocationSubscribeRequest(subscriptionId = c.readString()),
        )
      28 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.ROUTER_LOCATION_UNSUBSCRIBE,
          _routerLocationUnsubscribe =
            ClientRouterLocationUnsubscribeRequest(subscriptionId = c.readString()),
        )
      29 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.SECURE_STORAGE_SET,
          _secureStorageSet =
            ClientSecureStorageSetRequest(
              key = c.readString(),
              value = c.readString(),
              allowedHostsList = readStringList(c),
            ),
        )
      30 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.SECURE_STORAGE_HAS,
          _secureStorageHas = ClientSecureStorageHasRequest(key = c.readString()),
        )
      31 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.SECURE_STORAGE_REMOVE,
          _secureStorageRemove = ClientSecureStorageRemoveRequest(key = c.readString()),
        )
      32 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.BLOB_STAT,
          _blobStat = ClientBlobStatRequest(blobId = c.readString()),
        )
      33 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.BLOB_RELEASE,
          _blobRelease = ClientBlobReleaseRequest(blobId = c.readString()),
        )
      34 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.BLOB_URL,
          _blobUrl = ClientBlobUrlRequest(blobId = c.readString()),
        )
      35 ->
        ClientPluginCall(
          callbackId = callbackId,
          requestCase = ClientPluginCall.RequestCase.HOST_EVENTS_SUBSCRIBE,
        )
      else -> ClientPluginCall(callbackId = callbackId)
    }
  }

  fun decodeScriptExecutionResponseBuffer(bytes: ByteArray?): ClientScriptExecutionResponse {
    if (bytes == null || bytes.isEmpty()) return ClientScriptExecutionResponse()
    val c = UpbBinaryCursor(bytes)
    val result = c.readString()
    val error = c.readString()
    val count = c.readInt()
    if (count <= 0) return ClientScriptExecutionResponse(result, error)
    val calls = ArrayList<ClientPluginCall>(count)
    for (i in 0 until count) {
      calls.add(readPluginCall(c))
    }
    return ClientScriptExecutionResponse(result, error, calls)
  }
}

/**
 * Encodes a single-operation `StateDelta` (`operations =
 * [StatePatchOperation(state_path = stateKey, value = LiteralValue(string_value = stateVal))]`)
 * into standard Protobuf wire bytes.
 */
internal fun encodeSingleStateDeltaProto(stateKey: String, stateVal: String): ByteArray {
  fun writeVarint(out: java.io.ByteArrayOutputStream, value: Int) {
    var v = value
    while ((v and 0x7F.inv()) != 0) {
      out.write((v and 0x7F) or 0x80)
      v = v ushr 7
    }
    out.write(v)
  }

  fun writeLengthDelimited(out: java.io.ByteArrayOutputStream, fieldNumber: Int, data: ByteArray) {
    writeVarint(out, (fieldNumber shl 3) or 2)
    writeVarint(out, data.size)
    out.write(data)
  }

  val literalOut = java.io.ByteArrayOutputStream()
  writeLengthDelimited(literalOut, 1, stateVal.toByteArray(Charsets.UTF_8))

  val opOut = java.io.ByteArrayOutputStream()
  writeLengthDelimited(opOut, 3, literalOut.toByteArray())
  writeLengthDelimited(opOut, 5, stateKey.toByteArray(Charsets.UTF_8))

  val deltaOut = java.io.ByteArrayOutputStream()
  writeLengthDelimited(deltaOut, 3, opOut.toByteArray())
  return deltaOut.toByteArray()
}
