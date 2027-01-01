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

package com.google.aetherux.views.threelive

import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import com.google.aetherux.render.AetherBlobRegistry
import com.google.aetherux.render.BlobOwner
import com.google.aetherux.render.StateStore
import com.google.threelive.MiniJson
import com.google.threelive.ThreeLiveCapabilities
import com.google.threelive.ThreeLiveCapability
import com.google.threelive.XRLiveRuntimeSession
import java.io.ByteArrayOutputStream
import java.lang.reflect.Method
import java.net.HttpURLConnection
import java.net.URI
import java.net.URL
import java.util.Locale
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

private const val MAX_ROBOTICS_RECORDING_BYTES = 64 * 1024 * 1024
private const val ROBOTICS_TICK_THROTTLE_MS = 66L
private const val MAX_STRUCT_JSON_CHARS = 196_608
private val BLOB_ID_REGEX = Regex("^blob_[0-9a-zA-Z_-]+$")

/**
 * Optional reflection bridge to `com.google.threelive.robotics` (`:robotics:android`).
 *
 * Keeps `@aether/three-live` zero-dependency against `:robotics:android` when a consumer does not
 * link the optional robotics module, while activating full native Rust FK + deterministic `.tlrec`
 * replay automatically whenever `:robotics:android` is on the classpath.
 */
internal class ThreeLiveRoboticsBridge(
  private val onState: (Map<String, Any?>) -> Unit,
  private val onReplayTick: (Map<String, Any?>) -> Unit,
) {
  private val ioScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
  private val mainHandler = Handler(Looper.getMainLooper())

  private var session: XRLiveRuntimeSession? = null
  private var glbBytes: ByteArray? = null
  private var controller: Any? = null
  private var replay: Any? = null
  private var capabilities: ThreeLiveCapabilities = ThreeLiveCapabilities.NONE
  private var selectedLink: Map<String, Any?>? = null
  private var framesVisible: Boolean = false
  private var appliedRecordingProp: String = ""
  private var manualPoseActive: Boolean = false
  private var loadGeneration: Int = 0
  private var loadJob: Job? = null
  private var lastTickMs: Long = 0L
  private var lastTickKey: String = ""

  private val ctrlClass: Class<*>? by lazy {
    runCatching { Class.forName("com.google.threelive.robotics.ThreeLiveRoboticsController") }
      .getOrNull()
  }
  private val replayClass: Class<*>? by lazy {
    runCatching { Class.forName("com.google.threelive.robotics.ThreeLiveRoboticsReplayController") }
      .getOrNull()
  }

  // Cached reflected methods for per-frame paths (avoid repeated `getMethod` allocations).
  private val mReplayGetState: Method? by lazy {
    replayClass?.let { runCatching { it.getMethod("getState") }.getOrNull() }
  }
  private val mReplayAdvance: Method? by lazy {
    replayClass?.let { runCatching { it.getMethod("advance", Long::class.javaPrimitiveType) }.getOrNull() }
  }
  private val mReplayPlay: Method? by lazy {
    replayClass?.let { runCatching { it.getMethod("play") }.getOrNull() }
  }
  private val mReplayPause: Method? by lazy {
    replayClass?.let { runCatching { it.getMethod("pause") }.getOrNull() }
  }
  private val mReplaySeekTo: Method? by lazy {
    replayClass?.let { runCatching { it.getMethod("seekTo", Long::class.javaPrimitiveType) }.getOrNull() }
  }
  private val mReplaySetSpeed: Method? by lazy {
    replayClass?.let { runCatching { it.getMethod("setSpeed", Double::class.javaPrimitiveType) }.getOrNull() }
  }
  private val mReplaySetLooping: Method? by lazy {
    replayClass?.let { runCatching { it.getMethod("setLooping", Boolean::class.javaPrimitiveType) }.getOrNull() }
  }
  private val stateMethodCache = HashMap<String, Method?>()

  val isSupported: Boolean
    get() = ctrlClass != null

  val isReady: Boolean
    get() = controller != null

  fun attach(
    runtimeSession: XRLiveRuntimeSession,
    bytes: ByteArray,
    hasRoboticsPlugin: Boolean,
    initialFramesVisible: Boolean,
    caps: ThreeLiveCapabilities,
    initialRecording: String,
    store: StateStore?,
  ) {
    val wasReady = controller != null
    detach()
    capabilities = caps
    if (!hasRoboticsPlugin) {
      if (wasReady) emitState()
      return
    }
    val cCls = ctrlClass ?: return
    session = runtimeSession
    glbBytes = bytes
    framesVisible = initialFramesVisible
    appliedRecordingProp = ""
    manualPoseActive = false
    val ctrlBuilt =
      runCatching {
        val ctor = cCls.getConstructor(XRLiveRuntimeSession::class.java, ByteArray::class.java)
        ctor.newInstance(runtimeSession, bytes)
      }
    if (ctrlBuilt.isFailure) {
      detach()
      return
    }
    controller = ctrlBuilt.getOrNull()
    // Auto-detect embedded `.tlrec` recording independently so a corrupt embedded
    // recording never tears down valid FK joint posing.
    replayClass?.let { rCls ->
      replay =
        runCatching {
          val fromEmb =
            rCls.getMethod(
              "fromEmbeddedGlbOrNull",
              XRLiveRuntimeSession::class.java,
              ByteArray::class.java,
            )
          fromEmb.invoke(null, runtimeSession, bytes)
        }.getOrNull()
    }
    emitState()
    if (replay != null) emitReplayTick(force = true)
    val trimmedRec = initialRecording.trim()
    if (trimmedRec.isNotEmpty()) {
      appliedRecordingProp = trimmedRec
      loadRecordingFromProp(trimmedRec, store)
    }
  }

  fun syncConfig(
    nextFramesVisible: Boolean,
    nextRecording: String,
    nextCaps: ThreeLiveCapabilities,
    store: StateStore?,
  ) {
    capabilities = nextCaps
    if (controller == null) return
    if (framesVisible != nextFramesVisible) {
      framesVisible = nextFramesVisible
      emitState()
    }
    val trimmedRec = nextRecording.trim()
    if (trimmedRec != appliedRecordingProp) {
      appliedRecordingProp = trimmedRec
      if (trimmedRec.isEmpty()) {
        loadGeneration++
        loadJob?.cancel()
        loadJob = null
        closeQuietly(replay)
        replay = null
        manualPoseActive = false
        lastTickKey = ""
        emitState()
      } else {
        loadRecordingFromProp(trimmedRec, store)
      }
    }
  }

  fun detach() {
    loadGeneration++
    loadJob?.cancel()
    loadJob = null
    closeQuietly(replay)
    closeQuietly(controller)
    replay = null
    controller = null
    session = null
    glbBytes = null
    selectedLink = null
    appliedRecordingProp = ""
    manualPoseActive = false
    lastTickMs = 0L
    lastTickKey = ""
  }

  fun dispose() {
    detach()
    ioScope.cancel()
  }

  fun stepFrame(dtSec: Double) {
    val r = replay ?: return
    if (!dtSec.isFinite() || dtSec <= 0.0) return
    val st = invokeCached(mReplayGetState, r) ?: return
    val isPlaying = (invokeStateGetter(st, "getPlaying") as? Boolean) == true
    if (!isPlaying) return
    val dtNs = (dtSec * 1e9).toLong().coerceAtLeast(1L)
    runCatching {
      mReplayAdvance?.invoke(r, dtNs)
      emitReplayTick(force = false)
    }
  }

  fun handleOp(
    args: Map<String, Any?>,
    store: StateStore,
    onDone: (Result<Map<String, Any?>>) -> Unit,
  ) {
    val op = (args["op"] as? String)?.trim().orEmpty()
    if (op.isEmpty()) {
      onDone(Result.failure(IllegalArgumentException("threeLive.robotics: op is required")))
      return
    }
    if (!isSupported) {
      onDone(
        Result.success(
          linkedMapOf(
            "ok" to false,
            "supported" to false,
            "ready" to false,
            "error" to "ThreeLiveRobotics native module is not linked",
          )
        )
      )
      return
    }
    when (op) {
      "getState" -> onDone(Result.success(snapshot()))
      "setJoint" -> {
        val id = (args["id"] as? String).orEmpty()
        val value = parseDoubleArg(args["value"])
        if (id.isEmpty() || value == null || !value.isFinite()) {
          onDone(
            Result.failure(
              IllegalArgumentException("threeLive.robotics setJoint requires id and finite value")
            )
          )
          return
        }
        val c = controller
        if (c == null) {
          onDone(Result.success(snapshot(ok = false)))
          return
        }
        pauseReplayForManualPose()
        val applied =
          runCatching {
            c.javaClass
              .getMethod("setJoint", String::class.java, Double::class.javaPrimitiveType)
              .invoke(c, id, value) as? Boolean ?: false
          }.getOrDefault(false)
        if (applied) manualPoseActive = true
        emitState()
        onDone(Result.success(snapshot(ok = applied)))
      }
      "setJoints" -> {
        val raw = args["values"] as? Map<*, *>
        if (raw == null) {
          onDone(
            Result.failure(
              IllegalArgumentException("threeLive.robotics setJoints requires values object")
            )
          )
          return
        }
        val c = controller
        if (c == null) {
          onDone(Result.success(snapshot(ok = false)))
          return
        }
        val clean = LinkedHashMap<String, Double>()
        for ((k, v) in raw) {
          val ks = k as? String ?: continue
          val vd = parseDoubleArg(v) ?: continue
          if (vd.isFinite()) clean[ks] = vd
        }
        pauseReplayForManualPose()
        val applied =
          runCatching {
            c.javaClass.getMethod("setJoints", Map::class.java).invoke(c, clean) as? Boolean
              ?: false
          }.getOrDefault(false)
        if (applied) manualPoseActive = true
        emitState()
        onDone(Result.success(snapshot(ok = applied)))
      }
      "resetPose" -> {
        pauseReplayForManualPose()
        controller?.let { invokeMethod(it, "resetPose") }
        manualPoseActive = true
        emitState()
        onDone(Result.success(snapshot()))
      }
      "setFramesVisible" -> {
        framesVisible = parseBoolArg(args["visible"])
        emitState()
        onDone(Result.success(snapshot()))
      }
      "selectLinkForNode" -> {
        val ni = parseDoubleArg(args["nodeIndex"])?.toInt() ?: -1
        val c = controller
        selectedLink =
          if (c == null || ni < 0) {
            null
          } else {
            runCatching {
              val sel =
                c.javaClass
                  .getMethod("resolveLinkForNode", Int::class.javaPrimitiveType)
                  .invoke(c, ni)
              sel?.let { serializeLinkSelection(it) }
            }.getOrNull()
          }
        emitState()
        onDone(Result.success(snapshot()))
      }
      "loadRecording" -> loadRecordingOp(args, store, onDone)
      "unloadRecording" -> {
        loadGeneration++
        loadJob?.cancel()
        loadJob = null
        closeQuietly(replay)
        replay = null
        manualPoseActive = false
        lastTickKey = ""
        emitState()
        onDone(Result.success(snapshot()))
      }
      "play" -> {
        manualPoseActive = false
        replay?.let { runCatching { mReplayPlay?.invoke(it) } }
        emitReplayTick(force = true)
        onDone(Result.success(snapshot()))
      }
      "pause" -> {
        replay?.let { runCatching { mReplayPause?.invoke(it) } }
        emitReplayTick(force = true)
        onDone(Result.success(snapshot()))
      }
      "seek" -> {
        val t = parseDoubleArg(args["timeNs"])
        if (t == null || !t.isFinite() || t < 0.0) {
          onDone(
            Result.failure(
              IllegalArgumentException("threeLive.robotics seek requires non-negative timeNs")
            )
          )
          return
        }
        manualPoseActive = false
        val clamped = t.coerceAtMost(9_007_199_254_740_991.0).toLong()
        replay?.let { r -> runCatching { mReplaySeekTo?.invoke(r, clamped) } }
        emitReplayTick(force = true)
        onDone(Result.success(snapshot()))
      }
      "setSpeed" -> {
        val s = parseDoubleArg(args["speed"])
        if (s == null || !s.isFinite() || s <= 0.0) {
          onDone(
            Result.failure(
              IllegalArgumentException("threeLive.robotics setSpeed requires positive speed")
            )
          )
          return
        }
        replay?.let { r -> runCatching { mReplaySetSpeed?.invoke(r, s) } }
        emitReplayTick(force = true)
        onDone(Result.success(snapshot()))
      }
      "setLoop" -> {
        val lp = parseBoolArg(args["loop"])
        replay?.let { r -> runCatching { mReplaySetLooping?.invoke(r, lp) } }
        emitReplayTick(force = true)
        onDone(Result.success(snapshot()))
      }
      else -> onDone(Result.failure(IllegalArgumentException("Unknown threeLive.robotics op: $op")))
    }
  }

  private fun pauseReplayForManualPose() {
    val r = replay ?: return
    val st = invokeCached(mReplayGetState, r) ?: return
    if ((invokeStateGetter(st, "getPlaying") as? Boolean) == true) {
      runCatching { mReplayPause?.invoke(r) }
      emitReplayTick(force = true)
    }
  }

  private fun extractBlobId(raw: String): String {
    val s = raw.trim()
    if (s.isEmpty()) return ""
    if (s.startsWith("aether-blob://")) {
      val rest = s.removePrefix("aether-blob://").substringBefore('/').substringBefore('?').substringBefore('#')
      return if (BLOB_ID_REGEX.matches(rest)) rest else ""
    }
    return if (BLOB_ID_REGEX.matches(s)) s else ""
  }

  private fun loadRecordingFromProp(raw: String, store: StateStore?) {
    val bid = extractBlobId(raw)
    if (bid.isNotEmpty()) {
      if (store == null) return
      loadRecordingOp(mapOf("blobId" to bid), store) {}
    } else {
      val st = store ?: return
      loadRecordingOp(mapOf("url" to raw), st) {}
    }
  }

  private fun validateRemoteRecordingUrl(rawUrl: String): String {
    if (rawUrl.any { it.code < 0x20 || it.code == 0x7f }) {
      throw SecurityException("Disallowed control character in recording URL")
    }
    val uri = runCatching { URI(rawUrl) }.getOrNull()
      ?: throw IllegalArgumentException("Invalid recording URL")
    if (uri.rawUserInfo != null) {
      throw SecurityException("Userinfo is not allowed in recording URL")
    }
    val scheme = uri.scheme?.lowercase(Locale.ROOT).orEmpty()
    val host = uri.host?.lowercase(Locale.ROOT).orEmpty()
    if (host.isEmpty()) {
      throw SecurityException("Recording URL must include a host")
    }
    val isLoopback =
      host == "127.0.0.1" || host == "localhost" || host == "::1" || host == "[::1]"
    if (scheme != "https" && !(scheme == "http" && isLoopback)) {
      throw SecurityException("Disallowed recording URL scheme")
    }
    if (!capabilities.check(ThreeLiveCapability.REMOTE_CONTENT, "roboticsRecording", rawUrl)) {
      throw SecurityException("Capability 'remote_content' denied for roboticsRecording")
    }
    return rawUrl
  }

  private fun loadRecordingOp(
    args: Map<String, Any?>,
    store: StateStore,
    onDone: (Result<Map<String, Any?>>) -> Unit,
  ) {
    val activeSession = session
    val activeGlb = glbBytes
    val rCls = replayClass
    if (activeSession == null || activeGlb == null || rCls == null) {
      onDone(Result.success(snapshot(ok = false)))
      return
    }
    val rawBlobId = (args["blobId"] as? String)?.trim().orEmpty()
    val blobId = extractBlobId(rawBlobId).ifEmpty { rawBlobId }
    val urlStr = (args["url"] as? String)?.trim().orEmpty()
    val gen = ++loadGeneration
    loadJob?.cancel()
    loadJob = null
    if (blobId.isNotEmpty()) {
      val bytes =
        AetherBlobRegistry.read(
          store,
          blobId,
          BlobOwner(isTrusted = true, isMcpGuest = false, sessionOrigin = null),
        )
      if (bytes == null) {
        onDone(Result.failure(IllegalArgumentException("Unknown or expired recording blobId")))
        return
      }
      if (bytes.size > MAX_ROBOTICS_RECORDING_BYTES) {
        onDone(Result.failure(IllegalArgumentException("Recording exceeds 64 MiB limit")))
        return
      }
      bindReplayBytes(rCls, activeSession, activeGlb, bytes, gen, onDone)
      return
    }
    if (urlStr.isEmpty()) {
      onDone(
        Result.failure(
          IllegalArgumentException("threeLive.robotics loadRecording requires url or blobId")
        )
      )
      return
    }
    val validatedUrl =
      try {
        validateRemoteRecordingUrl(urlStr)
      } catch (e: Exception) {
        onDone(Result.failure(e))
        return
      }
    loadJob =
      ioScope.launch {
        val fetched =
          runCatching {
            val conn = (URL(validatedUrl).openConnection() as HttpURLConnection)
            conn.connectTimeout = 10_000
            conn.readTimeout = 20_000
            conn.instanceFollowRedirects = false
            try {
              val code = conn.responseCode
              if (code !in 200..299) throw IllegalStateException("HTTP $code")
              val len = conn.contentLengthLong
              if (len > MAX_ROBOTICS_RECORDING_BYTES) {
                throw IllegalStateException("Recording >64MiB")
              }
              val out = ByteArrayOutputStream()
              conn.inputStream.use { inp ->
                val buf = ByteArray(16 * 1024)
                var total = 0
                while (isActive) {
                  val n = inp.read(buf)
                  if (n <= 0) break
                  total += n
                  if (total > MAX_ROBOTICS_RECORDING_BYTES) {
                    throw IllegalStateException("Recording >64MiB")
                  }
                  out.write(buf, 0, n)
                }
              }
              if (!isActive) throw IllegalStateException("Recording load cancelled")
              out.toByteArray()
            } finally {
              conn.disconnect()
            }
          }
        val posted =
          mainHandler.post {
            fetched.fold(
              onSuccess = { bytes -> bindReplayBytes(rCls, activeSession, activeGlb, bytes, gen, onDone) },
              onFailure = { err -> onDone(Result.failure(err)) },
            )
          }
        if (!posted) {
          onDone(Result.failure(IllegalStateException("Main looper unavailable")))
        }
      }
  }

  private fun bindReplayBytes(
    rCls: Class<*>,
    activeSession: XRLiveRuntimeSession,
    activeGlb: ByteArray,
    tlrecBytes: ByteArray,
    gen: Int,
    onDone: (Result<Map<String, Any?>>) -> Unit,
  ) {
    if (gen != loadGeneration || session !== activeSession) {
      onDone(Result.failure(IllegalStateException("Recording load superseded")))
      return
    }
    val built =
      runCatching {
        val m =
          rCls.getMethod(
            "fromTlrec",
            XRLiveRuntimeSession::class.java,
            ByteArray::class.java,
            ByteArray::class.java,
          )
        m.invoke(null, activeSession, activeGlb, tlrecBytes)
      }
    built.fold(
      onSuccess = { nextReplay ->
        closeQuietly(replay)
        replay = nextReplay
        manualPoseActive = false
        lastTickKey = ""
        emitReplayTick(force = true)
        emitState()
        onDone(Result.success(snapshot()))
      },
      onFailure = { err -> onDone(Result.failure(err.cause ?: err)) },
    )
  }

  private fun emitState() {
    val snap = snapshot()
    val payload =
      linkedMapOf<String, Any?>(
        "ready" to (snap["ready"] == true),
        "robotIdsJson" to encodeBoundedJson(snap["robotIds"] ?: emptyList<Any>(), "[]"),
        "jointsJson" to encodeBoundedJson(snap["joints"] ?: emptyList<Any>(), "[]"),
        "framesJson" to encodeBoundedJson(snap["frames"] ?: emptyList<Any>(), "[]"),
        "selectedLinkJson" to
          (snap["selectedLink"]?.let { encodeBoundedJson(it, "null") } ?: "null"),
        "replayStateJson" to
          (snap["replayState"]?.let { encodeBoundedJson(it, "null") } ?: "null"),
      )
    onState(payload)
  }

  private fun emitReplayTick(force: Boolean) {
    val r = replay ?: return
    val st = invokeCached(mReplayGetState, r) ?: return
    val playing = (invokeStateGetter(st, "getPlaying") as? Boolean) == true
    val curNs = (invokeStateGetter(st, "getCurrentTimeNs") as? Number)?.toLong() ?: 0L
    val durNs = (invokeStateGetter(st, "getDurationNs") as? Number)?.toLong() ?: 0L
    val speed = (invokeStateGetter(st, "getSpeed") as? Number)?.toDouble() ?: 1.0
    val looping = (invokeStateGetter(st, "getLooping") as? Boolean) == true
    val statusStr = statusEnumToWire(invokeStateGetter(st, "getOverallStatus"))
    val key = "$playing:$statusStr:$speed:$looping"
    val now = SystemClock.uptimeMillis()
    if (!force && key == lastTickKey && now - lastTickMs < ROBOTICS_TICK_THROTTLE_MS) return
    val stateChanged = key != lastTickKey
    lastTickMs = now
    lastTickKey = key
    val gapStart = (invokeStateGetter(st, "getActiveGapStartNs") as? Number)?.toLong()
    val gapEnd = (invokeStateGetter(st, "getActiveGapEndNs") as? Number)?.toLong()
    val activeGap = if (gapStart != null && gapEnd != null) listOf(gapStart, gapEnd) else null
    val eePose = readPrimaryEePose()
    onReplayTick(
      linkedMapOf(
        "currentTimeNs" to curNs.toDouble(),
        "durationNs" to durNs.toDouble(),
        "playing" to playing,
        "speed" to speed,
        "looping" to looping,
        "overallStatus" to statusStr,
        "activeGapJson" to (activeGap?.let { encodeBoundedJson(it, "null") } ?: "null"),
        "eePoseJson" to (eePose?.let { encodeBoundedJson(it, "null") } ?: "null"),
      )
    )
    if (stateChanged) emitState()
  }

  private fun snapshot(ok: Boolean = true): Map<String, Any?> {
    val c = controller
    if (c == null) {
      return linkedMapOf(
        "ok" to ok,
        "supported" to isSupported,
        "ready" to false,
        "robotIds" to emptyList<String>(),
        "joints" to emptyList<Any>(),
        "frames" to emptyList<Any>(),
        "framesVisible" to framesVisible,
        "selectedLink" to null,
        "eePose" to null,
        "replayState" to null,
      )
    }
    val replayObj = replay?.let { invokeCached(mReplayGetState, it) }
    val activeReplayObj = if (manualPoseActive) null else replayObj
    val replayStatuses =
      activeReplayObj?.let { invokeStateGetter(it, "getJointStatuses") as? List<*> }
    val resolvedJoints =
      activeReplayObj?.let { invokeStateGetter(it, "getResolvedJoints") as? DoubleArray }
    val rawJoints = (invokeMethod(c, "getJoints") as? List<*>) ?: emptyList<Any?>()
    val robotIdSet = LinkedHashSet<String>()
    val joints = ArrayList<Map<String, Any?>>(rawJoints.size)
    rawJoints.forEachIndexed { idx, j ->
      if (j == null) return@forEachIndexed
      val rid = (invokeMethod(j, "getRobotId") as? String).orEmpty()
      if (rid.isNotEmpty()) robotIdSet.add(rid)
      val m = serializeJoint(j, resolvedJoints?.getOrNull(idx), replayStatuses?.getOrNull(idx))
      joints.add(m)
    }
    val rawFrames = (invokeMethod(c, "getFrames") as? List<*>) ?: emptyList<Any?>()
    val frames = ArrayList<Map<String, Any?>>(rawFrames.size)
    for (f in rawFrames) {
      if (f == null) continue
      val rid = (invokeMethod(f, "getRobotId") as? String).orEmpty()
      if (rid.isNotEmpty()) robotIdSet.add(rid)
      frames.add(
        linkedMapOf(
          "id" to (invokeMethod(f, "getId") as? String).orEmpty(),
          "robotId" to rid,
          "linkSemanticId" to (invokeMethod(f, "getLinkSemanticId") as? String).orEmpty(),
          "nodeIndex" to (invokeMethod(f, "getNodeIndex") as? Number)?.toInt(),
        )
      )
    }
    return linkedMapOf(
      "ok" to ok,
      "supported" to true,
      "ready" to true,
      "robotIds" to robotIdSet.toList(),
      "joints" to joints,
      "frames" to frames,
      "framesVisible" to framesVisible,
      "selectedLink" to selectedLink,
      "eePose" to readPrimaryEePose(),
      "replayState" to replayObj?.let { serializeReplayState(it) },
    )
  }

  private fun readPrimaryEePose(): Map<String, Any?>? {
    val c = controller ?: return null
    val rawFrames = (invokeMethod(c, "getFrames") as? List<*>) ?: return null
    if (rawFrames.isEmpty()) return null
    val eeRegex = Regex("gripper|tool|ee|tcp|tip|end_effector", RegexOption.IGNORE_CASE)
    val preferred =
      rawFrames.firstOrNull { f ->
        f != null && eeRegex.containsMatchIn((invokeMethod(f, "getId") as? String).orEmpty())
      } ?: rawFrames.lastOrNull() ?: return null
    val fid = (invokeMethod(preferred, "getId") as? String).orEmpty()
    if (fid.isEmpty()) return null
    val rid = (invokeMethod(preferred, "getRobotId") as? String).orEmpty()
    val target = if (replay != null && !manualPoseActive) replay!! else c
    val world =
      runCatching {
        target.javaClass.getMethod("getFramePose", String::class.java).invoke(target, fid)
      }.getOrNull()
    val robot =
      runCatching {
        target.javaClass
          .getMethod("getFramePoseInRobotSpace", String::class.java)
          .invoke(target, fid)
      }.getOrNull()
    if (world == null && robot == null) return null
    return linkedMapOf(
      "frameId" to fid,
      "robotId" to rid,
      "robotSpace" to robot?.let { serializePose(it) },
      "worldSpace" to world?.let { serializePose(it) },
    )
  }

  private fun serializeJoint(
    j: Any,
    overrideValue: Double?,
    trackStatusEnum: Any?,
  ): Map<String, Any?> {
    val out = linkedMapOf<String, Any?>(
      "id" to (invokeMethod(j, "getId") as? String).orEmpty(),
      "robotId" to (invokeMethod(j, "getRobotId") as? String).orEmpty(),
      "linkSemanticId" to (invokeMethod(j, "getLinkSemanticId") as? String).orEmpty(),
      "kind" to (invokeMethod(j, "getKind") as? String).orEmpty(),
      "value" to (overrideValue ?: (invokeMethod(j, "getValue") as? Number)?.toDouble() ?: 0.0),
      "defaultValue" to ((invokeMethod(j, "getDefaultValue") as? Number)?.toDouble() ?: 0.0),
    )
    (invokeMethod(j, "getLower") as? Number)?.toDouble()?.let { out["lower"] = it }
    (invokeMethod(j, "getUpper") as? Number)?.toDouble()?.let { out["upper"] = it }
    invokeMethod(j, "getMimic")?.let { mm ->
      out["mimic"] =
        linkedMapOf(
          "joint" to (invokeMethod(mm, "getJoint") as? String).orEmpty(),
          "multiplier" to ((invokeMethod(mm, "getMultiplier") as? Number)?.toDouble() ?: 1.0),
          "offset" to ((invokeMethod(mm, "getOffset") as? Number)?.toDouble() ?: 0.0),
        )
    }
    trackStatusEnum?.let { ts -> out["trackStatus"] = trackStatusToWire(ts) }
    return out
  }

  private fun serializeLinkSelection(sel: Any): Map<String, Any?> {
    val link = invokeMethod(sel, "getLink")
    val joint = invokeMethod(sel, "getJoint")
    val frames = (invokeMethod(sel, "getFrames") as? List<*>) ?: emptyList<Any?>()
    return linkedMapOf(
      "link" to
        link?.let {
          linkedMapOf(
            "semanticId" to (invokeMethod(it, "getSemanticId") as? String).orEmpty(),
            "robotId" to (invokeMethod(it, "getRobotId") as? String).orEmpty(),
          )
        },
      "joint" to joint?.let { serializeJoint(it, null, null) },
      "frames" to
        frames.mapNotNull { f ->
          f?.let {
            linkedMapOf(
              "id" to (invokeMethod(it, "getId") as? String).orEmpty(),
              "robotId" to (invokeMethod(it, "getRobotId") as? String).orEmpty(),
              "linkSemanticId" to (invokeMethod(it, "getLinkSemanticId") as? String).orEmpty(),
              "nodeIndex" to (invokeMethod(it, "getNodeIndex") as? Number)?.toInt(),
            )
          }
        },
    )
  }

  private fun serializePose(pose: Any): Map<String, Any?> {
    val t = (invokeMethod(pose, "getTranslation") as? DoubleArray)?.toList() ?: listOf(0.0, 0.0, 0.0)
    val q = (invokeMethod(pose, "getRotation") as? DoubleArray)?.toList()
      ?: listOf(0.0, 0.0, 0.0, 1.0)
    return linkedMapOf("translation" to t, "rotation" to q)
  }

  private fun serializeReplayState(st: Any): Map<String, Any?> {
    val gapStart = (invokeStateGetter(st, "getActiveGapStartNs") as? Number)?.toLong()
    val gapEnd = (invokeStateGetter(st, "getActiveGapEndNs") as? Number)?.toLong()
    val activeGap = if (gapStart != null && gapEnd != null) listOf(gapStart, gapEnd) else null
    val metaObj = invokeStateGetter(st, "getMetadata")
    val extraObj = metaObj?.let { invokeMethod(it, "getMetadata") }
    val rawGaps = (metaObj?.let { invokeMethod(it, "getTimelineGaps") } as? List<*>)
      ?: emptyList<Any?>()
    val gaps = ArrayList<Map<String, Any?>>()
    for (g in rawGaps.take(256)) {
      if (g == null) continue
      gaps.add(
        linkedMapOf(
          "startNs" to ((invokeMethod(g, "getStartNs") as? Number)?.toLong() ?: 0L),
          "endNs" to ((invokeMethod(g, "getEndNs") as? Number)?.toLong() ?: 0L),
          "kind" to
            if (invokeMethod(g, "getKind")?.toString() == "ALL") "all" else "partial",
        )
      )
    }
    return linkedMapOf(
      "playing" to ((invokeStateGetter(st, "getPlaying") as? Boolean) == true),
      "currentTimeNs" to ((invokeStateGetter(st, "getCurrentTimeNs") as? Number)?.toLong() ?: 0L),
      "durationNs" to ((invokeStateGetter(st, "getDurationNs") as? Number)?.toLong() ?: 0L),
      "speed" to ((invokeStateGetter(st, "getSpeed") as? Number)?.toDouble() ?: 1.0),
      "looping" to ((invokeStateGetter(st, "getLooping") as? Boolean) == true),
      "overallStatus" to statusEnumToWire(invokeStateGetter(st, "getOverallStatus")),
      "activeGap" to activeGap,
      "metadata" to
        linkedMapOf(
          "sourceFormat" to (metaObj?.let { invokeMethod(it, "getSourceFormat") as? String }.orEmpty()),
          "taskInstruction" to
            (extraObj?.let { invokeMethod(it, "getTaskInstruction") as? String }.orEmpty()),
          "timelineGaps" to gaps,
        ),
    )
  }

  private fun encodeBoundedJson(value: Any, fallback: String): String {
    val s = MiniJson.stringify(value)
    if (s.length <= MAX_STRUCT_JSON_CHARS) return s
    if (value is List<*>) {
      var lo = 0
      var hi = value.size
      while (lo < hi) {
        val mid = (lo + hi + 1) ushr 1
        if (MiniJson.stringify(value.subList(0, mid)).length <= MAX_STRUCT_JSON_CHARS) lo = mid
        else hi = mid - 1
      }
      return MiniJson.stringify(value.subList(0, lo))
    }
    return fallback
  }

  private fun parseDoubleArg(raw: Any?): Double? =
    when (raw) {
      is Number -> raw.toDouble()
      is String -> raw.trim().toDoubleOrNull()
      else -> null
    }

  private fun parseBoolArg(raw: Any?): Boolean =
    when (raw) {
      is Boolean -> raw
      is String -> raw.trim().equals("true", ignoreCase = true) || raw.trim() == "1"
      else -> false
    }

  private fun statusEnumToWire(v: Any?): String =
    when (v?.toString()) {
      "PARTIAL_GAP" -> "partial_gap"
      "ALL_GAP" -> "all_gap"
      "NO_DATA" -> "no_data"
      else -> "valid"
    }

  private fun trackStatusToWire(v: Any?): String =
    when (v?.toString()) {
      "GAP" -> "gap"
      "NO_DATA" -> "no_data"
      "UNTRACKED" -> "untracked"
      else -> "valid"
    }

  private fun invokeCached(method: Method?, target: Any): Any? =
    if (method == null) null else runCatching { method.invoke(target) }.getOrNull()

  private fun invokeStateGetter(stateObj: Any, name: String): Any? {
    val m =
      stateMethodCache.getOrPut(name) {
        runCatching { stateObj.javaClass.getMethod(name) }.getOrNull()
      }
    return invokeCached(m, stateObj)
  }

  private fun invokeMethod(target: Any, name: String): Any? =
    runCatching { target.javaClass.getMethod(name).invoke(target) }.getOrNull()

  private fun closeQuietly(obj: Any?) {
    if (obj is AutoCloseable) runCatching { obj.close() }
  }
}
