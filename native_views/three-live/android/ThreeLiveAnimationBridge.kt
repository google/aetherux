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

import android.os.SystemClock
import com.google.threelive.MiniJson
import com.google.threelive.ThreeLiveRenderer
import com.google.threelive.XRLiveRuntimeSession
import com.google.threelive.XRLiveSceneCoreHelper
import java.lang.reflect.Method
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min

private const val ANIM_TICK_THROTTLE_MS = 100L
private const val MIN_ANIM_SPEED = 0.1
private const val MAX_ANIM_SPEED = 4.0

internal data class AnimationClipMeta(
  val index: Int,
  val rawName: String,
  val displayName: String,
  val durationSec: Double,
)

/**
 * Cross-version glTF animation transport bridge for `@aether/three-live` on Android.
 *
 * When the linked `three-live` runtime exposes the deterministic transport methods added in v2.4+
 * (`getAnimationPlaybackState`, `selectAnimation(Int, Boolean?)`, `setAnimationPlaying`,
 * `setAnimationSpeed`, `setAnimationLoop`, `seekAnimation`), all operations delegate natively to
 * [ThreeLiveRenderer] via cached reflection (keeping Filament + `KhrAnimationPointerPlayer` in
 * lockstep).
 *
 * On older `three-live` builds (e.g. v2.3.0), it falls back cleanly to a deterministic clock
 * driving `renderer.stopAnimation()`, `renderer.evaluateAnimation(index, timeSec)`, and
 * `XRLiveRuntimeSession`'s pointer animation timeline.
 */
internal class ThreeLiveAnimationBridge(
  private val onTick: (Map<String, Any?>) -> Unit,
) {
  private var renderer: ThreeLiveRenderer? = null
  private var session: XRLiveRuntimeSession? = null
  private var clips: List<AnimationClipMeta> = emptyList()
  private var hasNativeTransport: Boolean = false

  // Cached reflection methods for v2.4+ ThreeLiveSceneRenderer transport API.
  private var mGetState: Method? = null
  private var mSelectIndex: Method? = null
  private var mSetPlaying: Method? = null
  private var mSetSpeed: Method? = null
  private var mSetLoop: Method? = null
  private var mSeek: Method? = null

  // Fallback deterministic transport state (also mirrors configured speed/loop).
  private var activeIndex: Int = -1
  private var playing: Boolean = false
  private var currentTimeSec: Double = 0.0
  private var speed: Double = 1.0
  private var looping: Boolean = true
  private var lifecyclePaused: Boolean = false
  private var wasPlayingBeforeLifecyclePause: Boolean = false
  private var appliedAutoplay: Boolean = false
  private var appliedAnimationName: String = ""

  // Tick throttle + deduplication + persistent active-clips transition state.
  private var lastTickMs: Long = 0L
  private var lastTickKey: String = ""
  private var wasPlayingForTick: Boolean = false
  private var emittedClips: Boolean = false

  val hasClips: Boolean
    get() = clips.isNotEmpty()

  fun setLifecyclePaused(paused: Boolean) {
    if (lifecyclePaused == paused) return
    lifecyclePaused = paused
    if (hasNativeTransport && clips.isNotEmpty()) {
      if (paused) {
        val currentlyPlaying = readCurrentPlaying()
        wasPlayingBeforeLifecyclePause = currentlyPlaying
        if (currentlyPlaying) {
          invokeNative(mSetPlaying, false)
        }
      } else if (wasPlayingBeforeLifecyclePause) {
        wasPlayingBeforeLifecyclePause = false
        invokeNative(mSetPlaying, true)
      }
    }
  }

  fun attach(
    renderer: ThreeLiveRenderer,
    glbBytes: ByteArray,
    autoplay: Boolean,
    animationName: String,
    runtimeSession: XRLiveRuntimeSession? = null,
  ) {
    val previouslyEmitted = emittedClips
    clearInternalState()
    this.renderer = renderer
    this.session = runtimeSession
    this.appliedAutoplay = autoplay
    this.appliedAnimationName = animationName
    probeNativeMethods(renderer)

    val glbClips = parseGlbAnimationClips(glbBytes)
    clips =
      if (hasNativeTransport) {
        val nativeSnap = readNativeSnapshot()
        if (nativeSnap != null && (nativeSnap.names.isNotEmpty() || glbClips.isNotEmpty())) {
          val count = max(glbClips.size, nativeSnap.names.size)
          (0 until count).map { i ->
            val glb = glbClips.getOrNull(i)
            val raw = glb?.rawName ?: nativeSnap.names.getOrNull(i).orEmpty()
            val disp = glb?.displayName ?: "Animation ${i + 1}"
            val dur =
              nativeSnap.durationsSec.getOrNull(i)?.takeIf { it.isFinite() && it >= 0.0 }
                ?: glb?.durationSec
                ?: 0.0
            AnimationClipMeta(i, raw, disp, dur)
          }
        } else {
          glbClips
        }
      } else {
        glbClips
      }

    if (clips.isEmpty()) {
      emittedClips = false
      if (previouslyEmitted) emitTick(force = true)
      return
    }

    val initialIdx =
      resolveClipIndex(null, animationName.ifBlank { null }).let { if (it >= 0) it else 0 }
    speed = 1.0
    looping = true
    activeIndex = initialIdx
    playing = autoplay
    wasPlayingForTick = autoplay
    wasPlayingBeforeLifecyclePause = autoplay && lifecyclePaused
    currentTimeSec = 0.0

    val startPlayingNow = autoplay && !lifecyclePaused
    if (hasNativeTransport) {
      invokeNative(mSetSpeed, speed)
      invokeNative(mSetLoop, looping)
      invokeNative(mSelectIndex, initialIdx, startPlayingNow)
    } else {
      renderer.stopAnimation()
      applyFallbackPose(initialIdx, 0.0)
    }
    emittedClips = true
    emitTick(force = true)
  }

  fun syncConfig(autoplay: Boolean, animationName: String) {
    val prevAutoplay = appliedAutoplay
    val prevName = appliedAnimationName
    appliedAutoplay = autoplay
    appliedAnimationName = animationName
    if (clips.isEmpty()) return

    var mutated = false
    if (animationName != prevName && animationName.isNotBlank()) {
      val idx = resolveClipIndex(null, animationName)
      if (idx >= 0 && idx != activeIndex) {
        val keepPlaying = readCurrentPlaying()
        selectClipInternal(idx, keepPlaying)
        mutated = true
      }
    }
    if (autoplay != prevAutoplay) {
      setPlayingInternal(autoplay)
      mutated = true
    }
    if (mutated) emitTick(force = true)
  }

  fun stepFrame(dtSec: Double) {
    if (lifecyclePaused || clips.isEmpty()) return
    val clampedDt = if (dtSec.isFinite() && dtSec > 0.0) min(dtSec, 0.25) else 0.0

    if (hasNativeTransport) {
      val snap = readNativeSnapshot() ?: return
      val isPlayingNow = snap.playing
      if (!isPlayingNow && !wasPlayingForTick) return
      val transition = isPlayingNow != wasPlayingForTick
      wasPlayingForTick = isPlayingNow
      emitTick(force = transition, preloadedNative = snap)
      return
    }

    if (!playing) {
      if (wasPlayingForTick) {
        wasPlayingForTick = false
        emitTick(force = true)
      }
      return
    }
    val clip = clips.getOrNull(activeIndex) ?: return
    val dur = clip.durationSec
    if (dur <= 0.0) {
      currentTimeSec = 0.0
      if (!looping) {
        playing = false
      }
    } else if (clampedDt > 0.0) {
      val next = currentTimeSec + clampedDt * speed
      if (looping) {
        val wrapped = next - floor(next / dur) * dur
        currentTimeSec = if (wrapped.isFinite()) wrapped.coerceIn(0.0, dur) else 0.0
      } else if (next >= dur) {
        currentTimeSec = dur
        playing = false
      } else {
        currentTimeSec = next.coerceIn(0.0, dur)
      }
    }
    applyFallbackPose(activeIndex, currentTimeSec)
    val finishedNow = !playing
    wasPlayingForTick = playing
    emitTick(force = finishedNow)
  }

  fun handleOp(args: Map<String, Any?>, allowStringCoercion: Boolean = false): Map<String, Any?> {
    val rawOp = args["op"]
    val op =
      (rawOp as? String)?.trim()
        ?: throw IllegalArgumentException("TypeError: threeLive.animation: op is required")
    if (op.isEmpty()) {
      throw IllegalArgumentException("TypeError: threeLive.animation: op is required")
    }
    return when (op) {
      "getState" -> buildSnapshot(ok = true)
      "selectClip" -> {
        val rawIndex = args["index"]
        val rawName = args["name"]
        if (rawIndex == null && rawName == null) {
          throw IllegalArgumentException(
            "TypeError: threeLive.animation selectClip requires index or name"
          )
        }
        val parsedIndex =
          if (rawIndex != null) {
            parseIntArg(rawIndex, allowStringCoercion)
              ?: throw IllegalArgumentException(
                "TypeError: threeLive.animation selectClip: index must be an integer"
              )
          } else {
            null
          }
        val parsedName =
          if (rawName != null) {
            rawName as? String
              ?: throw IllegalArgumentException(
                "TypeError: threeLive.animation selectClip: name must be a string"
              )
          } else {
            null
          }
        val rawPlay = args["play"]
        val explicitPlay: Boolean? =
          if (rawPlay == null) {
            null
          } else {
            parseBoolArg(rawPlay, allowStringCoercion)
              ?: throw IllegalArgumentException(
                "TypeError: threeLive.animation selectClip: play must be a boolean"
              )
          }
        if (clips.isEmpty()) {
          buildSnapshot(ok = false, error = "No animations in loaded scene")
        } else {
          val resolved = resolveClipIndex(parsedIndex, parsedName)
          if (resolved < 0) {
            buildSnapshot(ok = false, error = "Animation clip not found")
          } else {
            val nextPlay = explicitPlay ?: readCurrentPlaying()
            selectClipInternal(resolved, nextPlay)
            emitTick(force = true)
            buildSnapshot(ok = true)
          }
        }
      }
      "play" -> {
        if (clips.isEmpty()) {
          buildSnapshot(ok = false, error = "No animations in loaded scene")
        } else {
          setPlayingInternal(true)
          emitTick(force = true)
          buildSnapshot(ok = true)
        }
      }
      "pause" -> {
        if (clips.isNotEmpty()) {
          setPlayingInternal(false)
          emitTick(force = true)
        }
        buildSnapshot(ok = true)
      }
      "seek" -> {
        val t = parseFiniteDoubleArg(args["timeSec"], allowStringCoercion)
        if (t == null || t < 0.0) {
          throw IllegalArgumentException(
            "TypeError: threeLive.animation seek requires non-negative finite timeSec"
          )
        }
        if (clips.isEmpty()) {
          buildSnapshot(ok = false, error = "No animations in loaded scene")
        } else {
          seekInternal(t)
          emitTick(force = true)
          buildSnapshot(ok = true)
        }
      }
      "setSpeed" -> {
        val s = parseFiniteDoubleArg(args["speed"], allowStringCoercion)
        if (s == null || s <= 0.0) {
          throw IllegalArgumentException(
            "TypeError: threeLive.animation setSpeed requires positive finite speed"
          )
        }
        val clamped = s.coerceIn(MIN_ANIM_SPEED, MAX_ANIM_SPEED)
        speed = clamped
        if (clips.isNotEmpty()) {
          if (hasNativeTransport) {
            invokeNative(mSetSpeed, clamped)
          }
          emitTick(force = true)
        }
        buildSnapshot(ok = true)
      }
      "setLoop" -> {
        val loopVal =
          parseBoolArg(args["looping"], allowStringCoercion)
            ?: throw IllegalArgumentException(
              "TypeError: threeLive.animation setLoop requires boolean looping"
            )
        looping = loopVal
        if (clips.isNotEmpty()) {
          if (hasNativeTransport) {
            invokeNative(mSetLoop, loopVal)
          }
          emitTick(force = true)
        }
        buildSnapshot(ok = true)
      }
      else -> throw IllegalArgumentException("Unknown threeLive.animation op: $op")
    }
  }

  fun detach(emitReset: Boolean = false) {
    val previouslyEmitted = emittedClips
    clearInternalState()
    if (emitReset && previouslyEmitted) {
      emittedClips = false
      emitTick(force = true)
    } else if (!emitReset) {
      emittedClips = false
    }
  }

  fun dispose() {
    detach(emitReset = false)
  }

  private fun clearInternalState() {
    renderer = null
    session = null
    clips = emptyList()
    hasNativeTransport = false
    mGetState = null
    mSelectIndex = null
    mSetPlaying = null
    mSetSpeed = null
    mSetLoop = null
    mSeek = null
    activeIndex = -1
    playing = false
    currentTimeSec = 0.0
    speed = 1.0
    looping = true
    wasPlayingBeforeLifecyclePause = false
    lastTickMs = 0L
    lastTickKey = ""
    wasPlayingForTick = false
  }

  private fun applyFallbackPose(index: Int, timeSec: Double) {
    renderer?.evaluateAnimation(index, timeSec)
    val s = session ?: return
    val dur = clips.getOrNull(index)?.durationSec ?: 0.0
    s.setAnimationTimeScale(0.0)
    s.setAnimationDuration(dur)
    s.setAnimationCurrentTime(timeSec)
  }

  private fun selectClipInternal(index: Int, autoPlay: Boolean) {
    activeIndex = index
    currentTimeSec = 0.0
    playing = autoPlay
    wasPlayingForTick = autoPlay
    wasPlayingBeforeLifecyclePause = autoPlay && lifecyclePaused
    if (hasNativeTransport) {
      invokeNative(mSelectIndex, index, autoPlay && !lifecyclePaused)
    } else {
      renderer?.stopAnimation()
      applyFallbackPose(index, 0.0)
    }
  }

  private fun setPlayingInternal(nextPlaying: Boolean) {
    if (hasNativeTransport) {
      wasPlayingBeforeLifecyclePause = nextPlaying && lifecyclePaused
      if (!lifecyclePaused || !nextPlaying) {
        invokeNative(mSetPlaying, nextPlaying)
      }
      playing = nextPlaying
      wasPlayingForTick = nextPlaying
      return
    }
    if (nextPlaying) {
      val dur = clips.getOrNull(activeIndex)?.durationSec ?: 0.0
      if (!looping && dur > 0.0 && currentTimeSec >= dur - 1e-4) {
        currentTimeSec = 0.0
        applyFallbackPose(activeIndex, 0.0)
      }
      playing = true
      wasPlayingForTick = true
    } else {
      playing = false
      wasPlayingForTick = false
    }
  }

  private fun seekInternal(timeSec: Double) {
    val dur = clips.getOrNull(activeIndex)?.durationSec ?: 0.0
    val clamped = if (dur > 0.0) timeSec.coerceIn(0.0, dur) else 0.0
    currentTimeSec = clamped
    if (hasNativeTransport) {
      invokeNative(mSeek, clamped)
    } else if (activeIndex >= 0) {
      applyFallbackPose(activeIndex, clamped)
    }
  }

  private fun readCurrentPlaying(): Boolean {
    if (hasNativeTransport && clips.isNotEmpty()) {
      return readNativeSnapshot()?.playing ?: playing
    }
    return playing
  }

  private fun resolveClipIndex(index: Int?, name: String?): Int {
    if (index != null) {
      return if (index in clips.indices) index else -1
    }
    if (!name.isNullOrEmpty()) {
      val exactRaw = clips.indexOfFirst { it.rawName == name }
      if (exactRaw >= 0) return exactRaw
      val exactDisp = clips.indexOfFirst { it.displayName == name }
      if (exactDisp >= 0) return exactDisp
      val trimmed = name.trim()
      if (trimmed.isNotEmpty()) {
        val byTrim =
          clips.indexOfFirst { it.rawName.trim() == trimmed || it.displayName == trimmed }
        if (byTrim >= 0) return byTrim
        val parsed = trimmed.toIntOrNull()
        if (parsed != null && parsed in clips.indices) return parsed
      }
    }
    return -1
  }

  private fun buildSnapshot(
    ok: Boolean,
    error: String? = null,
    preloadedNative: NativeAnimSnapshot? = null,
  ): Map<String, Any?> {
    val clipList =
      clips.map { c ->
        linkedMapOf<String, Any?>(
          "index" to c.index,
          "name" to c.displayName,
          "durationSec" to c.durationSec,
        )
      }
    val nativeSnap =
      if (hasNativeTransport && clips.isNotEmpty()) (preloadedNative ?: readNativeSnapshot())
      else null
    val curIdx =
      when {
        clips.isEmpty() -> -1
        nativeSnap != null && nativeSnap.activeIndex in clips.indices -> nativeSnap.activeIndex
        activeIndex in clips.indices -> activeIndex
        else -> 0
      }
    val curName =
      when {
        curIdx < 0 -> ""
        else -> clips.getOrNull(curIdx)?.displayName ?: nativeSnap?.activeName.orEmpty()
      }
    val curPlaying = if (clips.isEmpty()) false else (nativeSnap?.playing ?: playing)
    val curTime = if (clips.isEmpty()) 0.0 else (nativeSnap?.currentTimeSec ?: currentTimeSec)
    val curDur =
      if (clips.isEmpty()) 0.0
      else (nativeSnap?.durationSec ?: clips.getOrNull(curIdx)?.durationSec ?: 0.0)
    val curSpeed = nativeSnap?.speed ?: speed
    val curLoop = nativeSnap?.looping ?: looping

    val out =
      linkedMapOf<String, Any?>(
        "ok" to ok,
        "ready" to clips.isNotEmpty(),
        "clips" to clipList,
        "activeIndex" to curIdx,
        "activeName" to curName,
        "playing" to curPlaying,
        "currentTimeSec" to curTime,
        "durationSec" to curDur,
        "speed" to curSpeed,
        "looping" to curLoop,
      )
    if (!error.isNullOrEmpty()) out["error"] = error
    return out
  }

  private fun emitTick(force: Boolean, preloadedNative: NativeAnimSnapshot? = null) {
    val now = SystemClock.uptimeMillis()
    if (!force && now - lastTickMs < ANIM_TICK_THROTTLE_MS) return
    val snap = buildSnapshot(ok = true, preloadedNative = preloadedNative)
    val idx = (snap["activeIndex"] as? Number)?.toInt() ?: -1
    val name = snap["activeName"] as? String ?: ""
    val t = (snap["currentTimeSec"] as? Number)?.toDouble() ?: 0.0
    val d = (snap["durationSec"] as? Number)?.toDouble() ?: 0.0
    val pl = snap["playing"] == true
    val sp = (snap["speed"] as? Number)?.toDouble() ?: 1.0
    val lp = snap["looping"] == true
    val key =
      String.format(
        java.util.Locale.US,
        "%d|%s|%.2f|%.2f|%b|%.3f|%b",
        idx,
        name,
        t,
        d,
        pl,
        sp,
        lp,
      )
    if (!force && key == lastTickKey) return
    lastTickMs = now
    lastTickKey = key
    onTick(
      linkedMapOf(
        "activeIndex" to idx,
        "activeName" to name,
        "currentTimeSec" to t,
        "durationSec" to d,
        "playing" to pl,
        "speed" to sp,
        "looping" to lp,
      )
    )
  }

  private fun probeNativeMethods(r: ThreeLiveRenderer) {
    val cls = r.javaClass
    mGetState = runCatching { cls.getMethod("getAnimationPlaybackState") }.getOrNull()
    // Kotlin `selectAnimation(animationIndex: Int, autoPlay: Boolean? = null)` compiles to
    // `(int, java.lang.Boolean)Z`; probe boxed Boolean first with primitive fallback.
    mSelectIndex =
      runCatching {
        cls.getMethod(
          "selectAnimation",
          Int::class.javaPrimitiveType,
          Boolean::class.javaObjectType,
        )
      }.getOrNull()
        ?: runCatching {
          cls.getMethod(
            "selectAnimation",
            Int::class.javaPrimitiveType,
            Boolean::class.javaPrimitiveType,
          )
        }.getOrNull()
    mSetPlaying =
      runCatching { cls.getMethod("setAnimationPlaying", Boolean::class.javaPrimitiveType) }
        .getOrNull()
    mSetSpeed =
      runCatching { cls.getMethod("setAnimationSpeed", Double::class.javaPrimitiveType) }
        .getOrNull()
    mSetLoop =
      runCatching { cls.getMethod("setAnimationLoop", Boolean::class.javaPrimitiveType) }
        .getOrNull()
    mSeek =
      runCatching { cls.getMethod("seekAnimation", Double::class.javaPrimitiveType) }
        .getOrNull()
    hasNativeTransport =
      mGetState != null &&
        mSelectIndex != null &&
        mSetPlaying != null &&
        mSetSpeed != null &&
        mSetLoop != null &&
        mSeek != null
  }

  private fun invokeNative(method: Method?, vararg args: Any?): Any? {
    val r = renderer ?: return null
    val m = method ?: return null
    return runCatching { m.invoke(r, *args) }.getOrNull()
  }

  private data class NativeAnimSnapshot(
    val names: List<String>,
    val durationsSec: List<Double>,
    val activeIndex: Int,
    val activeName: String,
    val playing: Boolean,
    val currentTimeSec: Double,
    val durationSec: Double,
    val speed: Double,
    val looping: Boolean,
  )

  private fun readNativeSnapshot(): NativeAnimSnapshot? {
    val snap = invokeNative(mGetState) ?: return null
    val cls = snap.javaClass
    return runCatching {
      val names =
        (cls.getMethod("getNames").invoke(snap) as? List<*>)?.mapNotNull { it?.toString() }
          ?: emptyList()
      val durations =
        (cls.getMethod("getDurationsSec").invoke(snap) as? List<*>)?.map {
          ((it as? Number)?.toDouble() ?: 0.0).takeIf { v -> v.isFinite() && v >= 0.0 } ?: 0.0
        } ?: emptyList()
      val idx = (cls.getMethod("getActiveIndex").invoke(snap) as? Number)?.toInt() ?: -1
      val name = cls.getMethod("getActiveName").invoke(snap)?.toString() ?: ""
      val pl = cls.getMethod("getPlaying").invoke(snap) as? Boolean ?: false
      val t =
        ((cls.getMethod("getCurrentTimeSec").invoke(snap) as? Number)?.toDouble() ?: 0.0)
          .takeIf { it.isFinite() && it >= 0.0 } ?: 0.0
      val d =
        ((cls.getMethod("getDurationSec").invoke(snap) as? Number)?.toDouble() ?: 0.0)
          .takeIf { it.isFinite() && it >= 0.0 } ?: 0.0
      val sp =
        ((cls.getMethod("getSpeed").invoke(snap) as? Number)?.toDouble() ?: 1.0)
          .takeIf { it.isFinite() && it > 0.0 } ?: 1.0
      val lp = cls.getMethod("getLooping").invoke(snap) as? Boolean ?: true
      NativeAnimSnapshot(names, durations, idx, name, pl, t, d, sp, lp)
    }.getOrNull()
  }

  private fun parseIntArg(v: Any?, allowString: Boolean): Int? =
    when (v) {
      is Int -> v
      is Long -> if (v in Int.MIN_VALUE..Int.MAX_VALUE) v.toInt() else null
      is Number -> {
        val d = v.toDouble()
        if (d.isFinite() && d == floor(d) && d >= Int.MIN_VALUE && d <= Int.MAX_VALUE) d.toInt()
        else null
      }
      is String -> if (allowString) v.trim().toIntOrNull() else null
      else -> null
    }

  private fun parseFiniteDoubleArg(v: Any?, allowString: Boolean): Double? =
    when (v) {
      is Number -> v.toDouble().takeIf { it.isFinite() }
      is String -> if (allowString) v.trim().toDoubleOrNull()?.takeIf { it.isFinite() } else null
      else -> null
    }

  private fun parseBoolArg(v: Any?, allowString: Boolean): Boolean? =
    when (v) {
      is Boolean -> v
      is String ->
        if (!allowString) null
        else
          when (v.trim().lowercase()) {
            "true" -> true
            "false" -> false
            else -> null
          }
      else -> null
    }
}

internal fun parseGlbAnimationClips(glbBytes: ByteArray): List<AnimationClipMeta> {
  if (glbBytes.isEmpty()) return emptyList()
  val jsonStr =
    runCatching {
      XRLiveSceneCoreHelper.extractGlbJsonChunk(
        ByteBuffer.wrap(glbBytes).order(ByteOrder.LITTLE_ENDIAN)
      )
    }.getOrNull() ?: return emptyList()
  val root = MiniJson.parseObjectOrNull(jsonStr) ?: return emptyList()
  val anims = root["animations"] as? List<*> ?: return emptyList()
  if (anims.isEmpty()) return emptyList()
  val accessors = root["accessors"] as? List<*> ?: emptyList<Any?>()
  val out = ArrayList<AnimationClipMeta>(anims.size)
  for (i in anims.indices) {
    val obj = anims[i] as? Map<*, *>
    val rawName = (obj?.get("name") as? String).orEmpty()
    val disp = rawName.trim().ifEmpty { "Animation ${i + 1}" }
    var maxDur = 0.0
    val samplers = obj?.get("samplers") as? List<*> ?: emptyList<Any?>()
    for (s in samplers) {
      val sMap = s as? Map<*, *> ?: continue
      val inputIdx = (sMap["input"] as? Number)?.toInt() ?: continue
      val acc = accessors.getOrNull(inputIdx) as? Map<*, *> ?: continue
      val maxArr = acc["max"] as? List<*> ?: continue
      val v = (maxArr.firstOrNull() as? Number)?.toDouble() ?: continue
      if (v.isFinite() && v > maxDur) maxDur = v
    }
    out.add(AnimationClipMeta(i, rawName, disp, max(0.0, maxDur)))
  }
  return out
}
