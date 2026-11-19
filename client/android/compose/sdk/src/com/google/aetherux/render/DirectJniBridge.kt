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

import androidx.annotation.Keep
import dalvik.annotation.optimization.CriticalNative
import dalvik.annotation.optimization.FastNative

/**
 * Direct high-performance JNI bridge for AetherUX Android SDK. Bypasses standard FFI runtime
 * overhead and mapping for hot-path operations.
 */
@Keep
object DirectJniBridge {
  init {
    // ViewportEngine already loads the shared library, but we load it here for robustness.
    // Note: Do NOT invoke native methods directly inside <clinit> because JNI_OnLoad resolves
    // this class via FindClass before calling RegisterNatives on it.
    JniSafe.ensureNativeLoaded()
  }

  /** Verifies that `@CriticalNative` register passing matches between Kotlin/JVM/ART and Rust. */
  fun verifyCriticalNativeAbi() {
    val magicA = 0x5AE7_4E12_1234_5678L
    val magicB = 0x1357_2468
    val magicC = 3.25f
    val expected = magicA xor magicB.toLong() xor magicC.toRawBits().toLong()
    val actual = nativeAbiSelfProbe(magicA, magicB, magicC)
    check(actual == expected) {
      "CriticalNative ABI self-probe mismatch: expected 0x${expected.toString(16)}, got 0x${actual.toString(16)}"
    }
  }

  /**
   * Load-time ABI self-probe verifying register passing across `@CriticalNative` on both ART and
   * host JVMs.
   */
  @Keep
  @CriticalNative
  @JvmStatic
  external fun nativeAbiSelfProbe(magicA: Long, magicB: Int, magicC: Float): Long

  /**
   * Loads binary DesignTokens Protobuf bytes into Rust Core's singleton CoreTokenResolver.
   *
   * Plain native: parses a proto and takes the resolver's write lock.
   */
  @JvmStatic external fun nativeLoadTokensBytes(bytes: ByteArray): Boolean

  /**
   * Resolves a color token key to ARGB long in Rust Core. Returns -1 if not found.
   *
   * Plain native: takes a read guard on the process-global token resolver. The lookup behind it is
   * short, but nativeLoadTokensBytes holds the matching write guard while it parses an entire
   * tokens proto, so a reader can be made to wait for exactly the unbounded work the fast tier
   * forbids.
   */
  @JvmStatic external fun nativeResolveColorTokenKey(key: String): Long

  /**
   * Resolves a color token key for the given scheme and contrast through the core's `TokenTheme`
   * fallback chain (`.hc.dark` / `.hc` / `.dark` / base). Returns -1 if the base token is unknown.
   *
   * Plain native, for the same reason as [nativeResolveColorTokenKey]: same lock, same writer.
   */
  @JvmStatic
  external fun nativeResolveColorForTheme(key: String, dark: Boolean, highContrast: Boolean): Long

  /**
   * Resolves a dimension token key to Dp float in Rust Core. Returns -1f if not found.
   *
   * Plain native, for the same reason as [nativeResolveColorTokenKey]: same lock, same writer.
   */
  @JvmStatic external fun nativeResolveDimensionTokenKey(key: String): Float

  /** Resolves a dimension token key, or a negative value for a token the resolver does not know. */
  @JvmStatic
  fun resolveDimensionToken(key: String): Float {
    if (key.isEmpty()) return -1f
    return nativeResolveDimensionTokenKey(key)
  }

  /**
   * Resolves a surface material token key to its `SurfaceMaterial` wire integer, or 0 if not found.
   */
  @JvmStatic external fun nativeResolveMaterialTokenKey(key: String): Int

  /** Resolves a string token key to its string value in Rust Core, or empty string if not found. */
  @JvmStatic external fun nativeResolveStringTokenKey(key: String): String

  /**
   * The Material Symbols name an ICON node's name (semantic name, alias, glyph name or `sys.icon.*`
   * token reference) draws with, from the shared icon table (`core/styles/icons.json`). Empty for
   * an `sf:` name; an unknown name comes back as written.
   */
  @JvmStatic external fun nativeResolveMaterialIcon(name: String): String

  /**
   * An ICON node's name's flags: [ICON_FLAG_MIRROR_RTL] (the Material glyph is flipped in
   * right-to-left layouts) and [ICON_FLAG_IMPLIES_OUTLINE] (an outline alias such as
   * `favorite_border`: draw the outline when the node's `icon_fill` is unspecified).
   */
  @JvmStatic external fun nativeIconFlags(name: String): Int

  /** [nativeIconFlags] bit (`aether_common::icons::FLAG_MIRROR_RTL`). */
  const val ICON_FLAG_MIRROR_RTL = 1

  /** [nativeIconFlags] bit (`aether_common::icons::FLAG_IMPLIES_OUTLINE`). */
  const val ICON_FLAG_IMPLIES_OUTLINE = 2

  /**
   * The app's Material icon corner style (`icon-style.family` token), as an `IconFamily` number.
   */
  @JvmStatic external fun nativeResolveIconFamily(): Int

  /**
   * The native token resolver's generation, which advances on every load and clear. Theme
   * derivations key on it. Returns 0 before the first bundle lands.
   *
   * Plain native: takes the resolver's read lock.
   */
  @JvmStatic external fun nativeTokensGeneration(): Long

  /**
   * Forgets every design token in the native resolver. For tests.
   *
   * Plain native: takes the resolver's write lock.
   */
  @JvmStatic external fun nativeClearTokens()

  /** Loads a serialized `IconBundle` into the native icon bundle resolver. */
  @JvmStatic external fun nativeLoadIconBundleBytes(bytes: ByteArray): Boolean

  /** Forgets the loaded `IconBundle` in the native icon bundle resolver (for tests). */
  @JvmStatic external fun nativeClearIconBundle()

  /** Generation counter of the native `IconBundle` resolver. */
  @JvmStatic external fun nativeIconBundleGeneration(): Long

  /**
   * Resolves an `IconGlyph` protobuf byte array from the native `IconBundle` for `(name, fill,
   * weight, platform)`, or `null` when absent.
   */
  @JvmStatic
  external fun nativeIconGlyph(name: String, fill: Int, weight: Int, platform: Int): ByteArray?

  /**
   * The app's bundled fonts the loaded tokens list (`app_fonts::encoded`): `D\tsans|mono\t<family>`
   * lines for the default families, then `F\t<family>\t<weight>\t<max weight>\t<0|1>\t<src>` per
   * face. See [Fonts].
   */
  @JvmStatic external fun nativeAppFontsEncoded(): String

  /** Advances whenever the app's bundled fonts change (`app_fonts::generation`). */
  @JvmStatic external fun nativeAppFontsGeneration(): Long

  /**
   * Hands FastText the font file at [path] for a face of bundled [family]
   * (`app_fonts::register_app_font_face`): its font id, `-2` when FastText does not draw the family
   * (not a default family), `-1` when the file does not load.
   */
  @JvmStatic
  external fun nativeRegisterAppFontFace(
    path: String,
    family: String,
    weight: Int,
    maxWeight: Int,
    italic: Boolean,
  ): Int

  /**
   * Resolves an experiment variation route path natively in Rust Core.
   *
   * @FastNative: the native is pure string concatenation over its three arguments -- no lock, no
   *   global state, no parsing. Not @CriticalNative because it takes and returns Strings and so
   *   needs a JNIEnv.
   */
  @JvmStatic
  @FastNative
  external fun nativeResolveExperimentRoute(
    baseRoute: String,
    studyId: String?,
    arm: String?,
  ): String

  /**
   * Formats a Double exactly as `Number.prototype.toString()` does, which is the one canonical
   * spelling of a number in this system's state and wire formats.
   *
   * Do not hand-write this in Kotlin. `Double.toString()` gives `"3.0"` and `"1.0E21"` where the
   * canonical form is `"3"` and `"1e+21"`, and the `if (d % 1.0 == 0.0) d.toLong().toString()`
   * shortcut is worse than inconsistent: `1e21 % 1.0 == 0.0` is true and `Double.toLong()`
   * saturates, so it yields `"9223372036854775807"` -- a wrong value, not a wrong format. Call
   * [LiteralValues.literalValueToStateString] rather than this directly.
   *
   * @FastNative: the native is bounded arithmetic over one Double plus a single string allocation
   *   -- no lock, no global state, no callback into Java, nothing that can block a GC suspension.
   *   Not @CriticalNative because it returns a String and so needs a JNIEnv. Same reasoning as
   *   [nativeResolveExperimentRoute]; the 23 methods demoted from @FastNative were demoted for
   *   taking locks or parsing protos, neither of which happens here.
   */
  @JvmStatic @FastNative external fun nativeJsNumberToString(value: Double): String

  /**
   * Invokes the 3-tier native memory pressure handler (1 = Light, 2 = Moderate, 3 = Critical).
   *
   * Plain native: a critical trim can evict the entire entity arena.
   */
  @JvmStatic external fun nativeTrimMemory(level: Int)

  /**
   * Dynamically enables or disables Boa ECMAScript execution at runtime (Full <-> Lean gate).
   *
   * Plain native: this is not the single atomic store the old comment claimed. Passing false shuts
   * the VM thread down and resets the context, which drops the entire JS heap, so the call costs
   * whatever that heap happens to hold.
   */
  @JvmStatic external fun nativeSetScriptingEnabled(enabled: Boolean)

  /**
   * Slot of each counter in the packed `LongArray` filled by [nativeGetMemoryStats].
   *
   * Mirrors `memory_stats_index` in `core/src/lib.rs`, which is the source of truth for the order.
   * Nothing here is positional at a call site: readers use these names, so reordering the native
   * packing is a one-line change in one file rather than a silent relabelling of a production
   * metric.
   *
   * A skew between this mirror and the `.so` is caught rather than misreported: the native returns
   * how many slots it wrote, and [withMemoryStats] rejects anything short of [FIELD_COUNT].
   */
  object MemoryStatsIndex {
    /** Bytes held by every live native UPB layout tree. */
    const val ACTIVE_UPB_TREE_BYTES: Int = 0
    /** Bytes held by the pre-derived layout cache. */
    const val PRE_DERIVED_CACHE_BYTES: Int = 1
    /** Number of entries in the pre-derived layout cache. */
    const val PRE_DERIVED_CACHE_ENTRIES: Int = 2
    /** Bytes held by the native entity arena. */
    const val ENTITY_ARENA_BYTES: Int = 3
    /** Number of entities in the native entity arena. */
    const val ENTITY_ARENA_COUNT: Int = 4
    /** 1 when the Boa VM thread is resident, 0 otherwise. */
    const val BOA_VM_RESIDENT: Int = 5
    /** Lifetime count of Boa script invocations. */
    const val BOA_INVOCATIONS_TOTAL: Int = 6
    /** Lifetime count of `onTrimMemory` events handled natively. */
    const val TRIM_EVENTS_TOTAL: Int = 7
    /** Lifetime count of cache and arena evictions. */
    const val EVICTION_COUNT: Int = 8
    /** Lifetime count of layout payloads rejected for exceeding the size ceiling. */
    const val BUDGET_EXCEEDED_COUNT: Int = 9

    /** Number of slots a destination array must have. */
    const val FIELD_COUNT: Int = 10

    /** Allocates a destination buffer for callers that want to own one. */
    @JvmStatic fun newBuffer(): LongArray = LongArray(FIELD_COUNT)
  }

  /**
   * Fills [out] with a snapshot of native memory and safety counters, indexed by
   * [MemoryStatsIndex], and returns the number of elements written.
   *
   * Writes nothing and throws `IllegalArgumentException` if [out] is shorter than
   * [MemoryStatsIndex.FIELD_COUNT]; returns 0 if the copy itself failed. The native verifies the
   * length itself rather than trusting this declaration, so an array from a stale build is
   * rejected, not overrun.
   *
   * This used to return a freshly allocated `LongArray`, which is the wrong shape for a counter
   * that exists to be polled: every sample produced garbage proportional to the sampling rate. The
   * caller now owns the buffer and reuses it, so a steady-state poll allocates nothing at all.
   *
   * Plain native: `collect_memory_stats` takes the global entity arena's read lock, and the
   * matching write lock is held across proto parses and whole-slab reinitialisation, so this call
   * can block for as long as a writer runs.
   *
   * @FastNative would stall the GC for that whole window, and @CriticalNative cannot take an array
   *   parameter at all. It must not be promoted to either.
   */
  @JvmStatic external fun nativeGetMemoryStats(out: LongArray): Int

  /**
   * The one reusable destination buffer for [withMemoryStats].
   *
   * Never handed out: [withMemoryStats] lends it for the duration of a call so a reader cannot
   * retain it and observe a later sample through it.
   */
  private val memoryStatsBuffer = LongArray(MemoryStatsIndex.FIELD_COUNT)

  /**
   * Takes a snapshot into the shared reusable buffer and passes it to [block], returning its
   * result, or null if the snapshot could not be taken.
   *
   * `@Synchronized` because the buffer is process-wide mutable state: two threads polling at once
   * would otherwise interleave writes into it and each read a mix of two samples. The lock is
   * uncontended in the expected single-poller case.
   *
   * [block] must not retain the array; copy out what it needs.
   */
  @JvmStatic
  @Synchronized
  fun <R> withMemoryStats(block: (LongArray) -> R): R? {
    val written = nativeGetMemoryStats(memoryStatsBuffer)
    if (written < MemoryStatsIndex.FIELD_COUNT) return null
    return block(memoryStatsBuffer)
  }

  // =========================================================================
  // EntityArena & Zero-Copy DirectByteBuffer JNI Declarations
  // =========================================================================

  /**
   * Reads a single entity field directly from the native EntityArena.
   *
   * Plain native: takes the process-global arena read lock, which the write side holds across proto
   * parses and whole-slab reinitialisation.
   */
  @JvmStatic external fun nativeEntityArenaGetField(entityKey: String, field: String): String?

  /**
   * Mutates a single entity field directly in the native EntityArena.
   *
   * Plain native: takes the arena *write* lock, the same one [nativeEntityArenaPutProto] is already
   * a plain native for.
   */
  @JvmStatic external fun nativeEntityArenaSetField(entityKey: String, field: String, value: String)

  /**
   * Injects raw Protobuf binary bytes for an entity into the native EntityArena and increments its
   * slab descriptor version.
   *
   * Plain native: takes the arena write lock.
   */
  @JvmStatic external fun nativeEntityArenaPutProto(entityKey: String, protoBytes: ByteArray)

  /**
   * Retrieves the raw Protobuf binary bytes for an entity from the native EntityArena.
   *
   * Plain native: arena read lock, plus a byte[] sized by the stored record.
   */
  @JvmStatic external fun nativeEntityArenaGetProto(entityKey: String): ByteArray?

  /**
   * Retrieves the full JSON representation of an entity record from the native EntityArena
   * (deprecated).
   *
   * @FastNative: the native is a stub that returns an empty string. It never reaches the arena and
   *   so never takes its lock. This is the one arena declaration that genuinely qualifies, and only
   *   because it does nothing -- if it is ever implemented it has to be demoted with the rest.
   */
  @JvmStatic @FastNative external fun nativeEntityArenaGetJson(entityKey: String): String?

  /**
   * Retrieves the ordered list of entity IDs for an EntitySet from native EntityArena.
   *
   * Plain native: arena read lock, then one jstring allocated per item, so both the time and the
   * local-reference pressure scale with the set size.
   */
  @JvmStatic external fun nativeEntityArenaGetSetItems(setId: String): Array<String>

  /**
   * Applies a binary StateDelta to native EntityArena.
   *
   * Plain native: takes a write lock on a process-global arena *and* parses a proto. Both lock
   * acquisition and proto parsing are disqualifying for @FastNative.
   */
  @JvmStatic external fun nativeEntityArenaApplyDelta(deltaBytes: ByteArray): Boolean

  /**
   * Applies an optimistic mutation to native EntityArena under a rollback ID.
   *
   * Plain native, for the same reason as [nativeEntityArenaApplyDelta].
   */
  @JvmStatic
  external fun nativeEntityArenaApplyOptimistic(rollbackId: String, deltaBytes: ByteArray): Boolean

  /**
   * Commits an optimistic mutation in native EntityArena.
   *
   * Plain native: arena write lock, and the commit rewrites every descriptor the mutation touched.
   */
  @JvmStatic external fun nativeEntityArenaCommit(rollbackId: String): Boolean

  /**
   * Rolls back an optimistic mutation in native EntityArena.
   *
   * Plain native, for the same reason as [nativeEntityArenaCommit].
   */
  @JvmStatic external fun nativeEntityArenaRollback(rollbackId: String): Boolean

  /**
   * Returns a zero-copy DirectByteBuffer mapping the adaptive native EntityArena memory slab.
   *
   * Plain native: reads the slab pointer and length under the arena read lock, and allocating the
   * DirectByteBuffer is itself a JNI object allocation.
   */
  @JvmStatic external fun nativeEntityArenaGetDirectBuffer(): java.nio.ByteBuffer?

  /**
   * Reconfigures the native EntityArena memory slab capacity (clamped between 256 and 65,536
   * slots).
   *
   * Plain native: the most expensive call in this file. It holds the arena write lock while it runs
   * one seqlock transaction per slot -- up to 65,536 of them -- and then re-indexes every surviving
   * record.
   */
  @JvmStatic external fun nativeEntityArenaInit(capacity: Int): Boolean

  /**
   * Retrieves the current capacity of the native EntityArena descriptor slab.
   *
   * Plain native: the read itself is trivial, but it is still behind the arena read lock, so it can
   * be made to wait on [nativeEntityArenaInit].
   */
  @JvmStatic external fun nativeEntityArenaGetCapacity(): Int

  /**
   * Retrieves the layout generation of the native EntityArena descriptor slab.
   *
   * The value changes whenever the slab is rebuilt -- an explicit [nativeEntityArenaInit], or an
   * automatic tombstone compaction or growth -- which moves descriptors to new slots and may change
   * the slab length. A buffer from [nativeEntityArenaGetDirectBuffer] or a slot index taken under
   * one generation must be re-fetched once this differs. See [EntityDescriptorSlab].
   *
   * Plain native, behind the arena read lock like [nativeEntityArenaGetCapacity].
   */
  @JvmStatic external fun nativeEntityArenaGetSlabGeneration(): Long

  // =========================================================================
  // Server Action & Form Wire Format Helpers (Rust-backed)
  // =========================================================================

  /** Wire-ready HTTP headers and payload prepared by the Rust core for a server action. */
  data class PreparedServerActionRequest(
    val contentType: String,
    val accept: String,
    val body: ByteArray,
  )

  private fun flattenStringMap(fields: Map<String, String>): Array<String> {
    if (fields.isEmpty()) return emptyArray()
    val flat = Array(fields.size * 2) { "" }
    var i = 0
    for ((k, v) in fields) {
      flat[i++] = k
      flat[i++] = v
    }
    return flat
  }

  /** Serializes [fields] into a deterministic RFC 8259 JSON object via Rust `serde_json`. */
  @JvmStatic
  fun formDataJson(fields: Map<String, String>): String =
    nativeFormDataJson(flattenStringMap(fields))

  /**
   * Prepares the wire headers (`Content-Type` and `Accept`) and payload bytes for a `SERVER_ACTION`
   * sent over [transport] (`ActionTransport` enum number): for HTTP, the fields encoded per
   * [encType] (`FormEncType` number: 0 / 1 a JSON object, 3 urlencoded, 4 multipart, 5 text), or a
   * gRPC-framed `FormData` carrying [action] and [rollbackId] for gRPC
   * (`aether_prepare_server_action_request_with_encoding`).
   */
  @JvmStatic
  fun prepareServerActionRequest(
    transport: Int,
    action: String,
    rollbackId: String,
    fields: Map<String, String>,
    encType: Int = 0,
  ): PreparedServerActionRequest {
    val headers = arrayOfNulls<String>(2)
    val body =
      nativePrepareServerActionRequest(
        transport,
        encType,
        action,
        rollbackId,
        flattenStringMap(fields),
        headers,
      ) ?: ByteArray(0)
    return PreparedServerActionRequest(
      contentType = headers[0] ?: "application/json; charset=utf-8",
      accept = headers[1] ?: "application/json",
      body = body,
    )
  }

  @JvmStatic external fun nativeFormDataJson(flatPairs: Array<String>): String

  /**
   * The typed payload of an `INVOKE_HOST_FUNCTION` command of message type [payloadType] with its
   * evaluated [args] written in (each arg whose key is a dotted field path of the message), so a
   * lite-runtime handler gets the final message; `null` when the type has no registered
   * `ProtoSchemaTable` schema or no arg names one of its fields (`aether_patch_host_payload`).
   */
  @JvmStatic
  fun patchHostPayload(
    payloadType: String,
    payload: ByteArray,
    args: Map<String, String>,
  ): ByteArray? =
    if (payloadType.isEmpty() || args.isEmpty()) null
    else nativePatchHostPayload(payloadType, payload, flattenStringMap(args))

  /** Registers a serialized `ProtoSchemaTable` (`aether_load_proto_schema_table_bytes`). */
  @JvmStatic fun loadProtoSchemaTable(bytes: ByteArray): Boolean = nativeLoadProtoSchemaTable(bytes)

  @JvmStatic
  external fun nativePatchHostPayload(
    payloadType: String,
    payload: ByteArray,
    flatPairs: Array<String>,
  ): ByteArray?

  @JvmStatic external fun nativeLoadProtoSchemaTable(bytes: ByteArray): Boolean

  /**
   * The canonical error-key message for a non-2xx HTTP response: `HTTP <status> <IANA phrase>`
   * (STATE_SEMANTICS §5). Shared with iOS, SSR and the web runtime through the Rust core.
   */
  @JvmStatic fun httpErrorMessage(status: Int): String = nativeHttpErrorMessage(status)

  /**
   * The canonical error-key message for a failure before any HTTP response: `Network error: <kind>`
   * with [kind] one of `offline`, `timeout`, `dns`, `tls`, `aborted`, `unknown`.
   */
  @JvmStatic fun networkErrorMessage(kind: String): String = nativeNetworkErrorMessage(kind)

  @JvmStatic external fun nativeHttpErrorMessage(status: Int): String

  @JvmStatic external fun nativeNetworkErrorMessage(kind: String): String

  @JvmStatic
  external fun nativePrepareServerActionRequest(
    transport: Int,
    encType: Int,
    action: String,
    rollbackId: String,
    flatPairs: Array<String>,
    outHeaders: Array<String?>,
  ): ByteArray?

  @JvmStatic
  external fun nativeEncodeClientLogBatch(
    level: String,
    tag: String,
    source: String,
    message: String,
    stack: String?,
  ): ByteArray?

  @JvmStatic
  external fun nativeEncodeSingleStateDelta(
    op: Int,
    statePath: String,
    stringValue: String,
  ): ByteArray?

  @JvmStatic external fun nativeDecodeCanvasCommands(protoBytes: ByteArray): ByteArray?

  @JvmStatic external fun nativeDecodeNavigationPayload(protoBytes: ByteArray): ByteArray?

  @JvmStatic external fun nativeDecodeStateDelta(protoBytes: ByteArray): ByteArray?

  @JvmStatic external fun nativeDecodeScriptExecutionResponse(protoBytes: ByteArray): ByteArray?

  @JvmStatic external fun nativeEncodePluginResult(cursorBytes: ByteArray): ByteArray?

  @JvmStatic external fun nativeDecodeAction(protoBytes: ByteArray): ByteArray?

  @JvmStatic external fun nativeDecodeCommand(protoBytes: ByteArray): ByteArray?

  @JvmStatic external fun nativeDecodePluginCall(protoBytes: ByteArray): ByteArray?

  @JvmStatic external fun nativeDecodeExpr(protoBytes: ByteArray): ByteArray?

  @JvmStatic external fun nativeDecodeLiteralValue(protoBytes: ByteArray): ByteArray?
}
