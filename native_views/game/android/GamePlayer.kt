/*
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */

package com.google.aetherux.views.game

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.view.Choreographer
import android.view.Surface
import android.view.SurfaceHolder
import android.view.SurfaceView
import com.google.aetherux.render.ScriptModules
import com.google.threelive.filament.PrefabRenderer
import com.google.threelive.simulation.ThreeLiveSimulation
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.FloatBuffer
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import org.json.JSONArray
import org.json.JSONObject

/** Where the build puts what `tools/compile_game.py` makes. */
private const val ASSETS = "aether_native_views/GameView"
private const val MODULE = "@aether/game/rules"
private const val SIMULATION = "three-live-simulation"

/**
 * High enough that only a rule that never ends reaches it. Stopping a rule part way loses the game,
 * so a slow one is left to finish, and the game slows down instead.
 */
private const val LIMITS =
  """{"callCeilingMs": 2000, "loadCeilingMs": 5000, "loopIterations": 1000000}"""

/** What to draw, as `__aether_game__.frame` returns it (`js/game_runtime.js`). */
internal class GameFrame(bytes: ByteArray) {
  val camera = FloatArray(7)
  val poses: FloatBuffer
  /** What changed for the screen, or null. */
  val changes: JSONObject?

  init {
    val data = ByteBuffer.wrap(bytes).order(ByteOrder.nativeOrder())
    check(data.getInt(0) == 1) { "this app's game files and libraries don't match" }
    val textLength = data.getInt(4)
    val poseLength = data.getInt(8)
    data.position(12)
    val numbers = data.slice().order(ByteOrder.nativeOrder()).asFloatBuffer()
    numbers.get(camera)
    numbers.limit(camera.size + poseLength)
    poses = numbers.slice()
    val text = String(bytes, bytes.size - textLength, textLength, Charsets.UTF_8)
    changes = if (textLength > 0) JSONObject(text) else null
  }
}

/**
 * Plays one level: rules and simulation on the game thread, drawing on the main thread.
 *
 * Each displayed frame asks the game thread for the next one and draws the latest that is ready. A
 * game that falls behind is asked less often and given more time to catch up on, and it runs every
 * tick it is given (`MAX_TICKS` in the runtime), so a slow phone plays the same game more slowly.
 * All methods are for the main thread.
 */
internal class GamePlayer(
  private val context: Context,
  /** Status, error, and state, whenever one of them changed. */
  private val onChange: (String, String, Map<String, Any?>) -> Unit,
) : SurfaceHolder.Callback, Choreographer.FrameCallback {
  private val main = Handler(Looper.getMainLooper())
  private val renderer = PrefabRenderer()
  private val game: ExecutorService = Executors.newSingleThreadExecutor { Thread(it, "aether-game") }

  val view = SurfaceView(context).also { it.holder.addCallback(this) }

  /** What the player asks for: right and toward the camera, from -1 to 1. */
  var moveX = 0f
  var moveZ = 0f
  private var jump = false

  private var loaded = false
  private var running = false
  private var disposed = false
  private var asked = false
  private var lastFrameNanos = 0L
  private var elapsed = 0.0
  private var frame: GameFrame? = null
  private var status = "loading"
  private var error = ""
  private val state = LinkedHashMap<String, Any?>()

  init {
    onGameThread({ register() }) {}
  }

  fun jump() {
    jump = true
  }

  /** Starts [level], or the first one if empty. */
  fun load(level: String) {
    loaded = false
    frame = null
    onGameThread({
      val index = JSONObject(text("game.json"))
      val levels = index.getJSONArray("levels")
      val name = level.ifEmpty { levels.getString(0) }
      val json = text("levels/$name.json")
      val drawn = JSONObject(json).getJSONArray("drawn")
      val models = List(drawn.length()) { bytes("${drawn.getString(it)}.glb") }
      call("load", ScriptModules.Arg.Str(json))
      models to JSONObject(json).optString("background")
    }) { (models, background) ->
      renderer.load(models)
      if (background.isNotEmpty()) {
        renderer.setBackground(android.graphics.Color.parseColor(background))
      }
      loaded = true
    }
  }

  /** Whether game time passes. */
  fun setRunning(value: Boolean) {
    if (running == value || disposed) return
    running = value
    // Time spent paused never happened.
    lastFrameNanos = 0L
    if (value) Choreographer.getInstance().postFrameCallback(this)
  }

  fun send(command: String, payloadJson: String) {
    onGameThread({
      call("send", ScriptModules.Arg.Str(command), ScriptModules.Arg.Str(payloadJson))
    }) {}
  }

  fun restart() {
    onGameThread({ call("restart") }) {}
  }

  fun dispose() {
    setRunning(false)
    disposed = true
    game.execute { runCatching { call("dispose") } }
    game.shutdown()
    renderer.dispose()
  }

  override fun doFrame(frameTimeNanos: Long) {
    if (!running) return
    Choreographer.getInstance().postFrameCallback(this)
    if (lastFrameNanos != 0L) elapsed += (frameTimeNanos - lastFrameNanos) / 1e9
    lastFrameNanos = frameTimeNanos
    if (loaded && !asked && status != "error") ask()
    frame?.let { renderer.draw(it.poses, it.camera, frameTimeNanos) }
  }

  private fun ask() {
    val arguments =
      arrayOf(
        ScriptModules.Arg.Number(elapsed),
        ScriptModules.Arg.Number(moveX.toDouble()),
        ScriptModules.Arg.Number(moveZ.toDouble()),
        ScriptModules.Arg.Bool(jump),
      )
    elapsed = 0.0
    jump = false
    asked = true
    onGameThread({ GameFrame((call("frame", *arguments) as ScriptModules.Value.Bytes).value) }) {
      asked = false
      // A level may have been switched in the meantime.
      if (loaded) {
        frame = it
        it.changes?.let(::report)
      }
    }
  }

  private fun report(changes: JSONObject) {
    for (key in changes.keys()) {
      when (key) {
        "status" -> status = changes.getString(key)
        "error" -> error = changes.getString(key)
        else -> state[key.removePrefix("state.")] = plain(changes.get(key))
      }
    }
    onChange(status, error, state)
  }

  /** Runs [work] on the game thread and [then] with its result on the main thread. */
  private fun <T> onGameThread(work: () -> T, then: (T) -> Unit) {
    if (disposed) return
    game.execute {
      val result = runCatching(work)
      main.post {
        if (disposed) return@post
        result.mapCatching(then).onFailure {
          asked = false
          status = "error"
          error = it.message ?: it.toString()
          onChange(status, error, state)
        }
      }
    }
  }

  private fun register() {
    System.loadLibrary(ThreeLiveSimulation.LIBRARY)
    ScriptModules.registerKernelLibrary(
      SIMULATION,
      ThreeLiveSimulation.FILE,
      ThreeLiveSimulation.TABLE_SYMBOL,
      ThreeLiveSimulation.ABI_SYMBOL,
      ThreeLiveSimulation.FREE_SYMBOL,
    )
    val sources = listOf(text("runtime.js"), text("game.js"))
    ScriptModules.register(MODULE, sources, LIMITS, listOf(SIMULATION))
  }

  private fun call(function: String, vararg arguments: ScriptModules.Arg): ScriptModules.Value =
    ScriptModules.call(MODULE, "__aether_game__.$function", arguments.toList())

  private fun bytes(path: String): ByteArray =
    try {
      context.assets.open("$ASSETS/$path").use { it.readBytes() }
    } catch (e: IOException) {
      throw IOException("$path isn't in this app. Is it in src/game?", e)
    }

  private fun text(path: String) = bytes(path).decodeToString()

  override fun surfaceCreated(holder: SurfaceHolder) = setSurface(holder.surface)

  override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
    if (!disposed) renderer.resize(width, height)
  }

  override fun surfaceDestroyed(holder: SurfaceHolder) = setSurface(null)

  private fun setSurface(surface: Surface?) {
    if (!disposed) renderer.setSurface(surface)
  }
}

/** JSON as the maps, lists, and values that an event can carry. */
private fun plain(value: Any?): Any? =
  when (value) {
    is JSONObject -> value.keys().asSequence().associateWith { plain(value.get(it)) }
    is JSONArray -> List(value.length()) { plain(value.get(it)) }
    JSONObject.NULL -> null
    else -> value
  }
