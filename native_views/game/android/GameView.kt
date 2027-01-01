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

import android.os.Handler
import android.os.Looper
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.BasicText
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import com.google.aetherux.render.AsyncHostFunction
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.HostFunctionReply
import com.google.aetherux.render.NativeViewPolicy
import com.google.aetherux.render.NativeViewScope
import com.google.aetherux.render.NativeViews
import java.lang.ref.WeakReference
import kotlin.math.hypot
import kotlin.math.roundToInt
import org.json.JSONObject

/** Registers `@aether/game` (`<GameView>`). Called by the generated registry. */
fun registerGameView() {
  // Game rules are the app's own code.
  NativeViews.register("GameView", policy = NativeViewPolicy(untrustedBlocked = true)) { modifier ->
    GameView(modifier)
  }
}

/** The game on screen, for `game.send` and `game.restart`. */
private var current = WeakReference<GamePlayer>(null)

/** Registers `game.send` and `game.restart`. Called by the generated registry. */
fun registerGameHostFunctions() {
  fun register(name: String, run: (GamePlayer, JSONObject) -> Unit) {
    if (HostFunctionRegistry.isRegistered(name)) return
    val handler = AsyncHostFunction { call, callback ->
      Handler(Looper.getMainLooper()).post {
        callback.complete(
          runCatching {
            val player = current.get() ?: error("$name: there is no <GameView> on screen")
            val arguments =
              if (call.rawArgsJson.isNotEmpty()) JSONObject(call.rawArgsJson)
              else JSONObject(call.args as Map<*, *>)
            run(player, arguments)
            HostFunctionReply()
          }
        )
      }
    }
    HostFunctionRegistry.registerAsync(name, allowUntrusted = false, handler = handler)
  }
  register("game.restart") { player, _ -> player.restart() }
  register("game.send") { player, arguments ->
    val payload = arguments.opt("payload")
    // `JSONObject.wrap` and back gives valid JSON for plain values too.
    val json = if (payload == null) "" else JSONObject.wrap(payload).let(::jsonText)
    player.send(arguments.getString("command"), json)
  }
}

private fun jsonText(value: Any?): String =
  if (value is String) JSONObject.quote(value) else value.toString()

@Composable
private fun NativeViewScope.GameView(modifier: Modifier) {
  val context = LocalContext.current
  val scope by rememberUpdatedState(this)
  val player = remember {
    GamePlayer(context) { status, error, state ->
      scope.dispatch("onChange", "status" to status, "error" to error, "state" to state)
    }
  }
  val level = props.string("level").orEmpty()
  LaunchedEffect(level) { player.load(level) }

  val lifecycle = LocalLifecycleOwner.current.lifecycle
  var resumed by remember { mutableStateOf(lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED)) }
  val paused = props.boolean("paused") ?: false
  LaunchedEffect(resumed, paused) { player.setRunning(resumed && !paused) }
  DisposableEffect(lifecycle) {
    val observer = LifecycleEventObserver { _, event ->
      if (event == Lifecycle.Event.ON_RESUME) resumed = true
      // Right away, before the app loses the processor.
      if (event == Lifecycle.Event.ON_PAUSE) {
        resumed = false
        player.setRunning(false)
      }
    }
    lifecycle.addObserver(observer)
    onDispose { lifecycle.removeObserver(observer) }
  }
  DisposableEffect(Unit) {
    current = WeakReference(player)
    onDispose {
      if (current.get() === player) current.clear()
      player.dispose()
    }
  }

  Box(modifier) {
    AndroidView(factory = { player.view }, modifier = Modifier.fillMaxSize())
    if (props.string("controls") != "none") Controls(player)
  }
}

private val TRANSLUCENT = Color(0x59FFFFFF)

/** A joystick and a jump button. */
@Composable
private fun BoxScope.Controls(player: GamePlayer) {
  var knob by remember { mutableStateOf(Offset.Zero) }
  DisposableEffect(Unit) {
    onDispose {
      player.moveX = 0f
      player.moveZ = 0f
    }
  }
  Box(
    Modifier.align(Alignment.BottomStart)
      .safeDrawingPadding()
      .padding(24.dp)
      .size(128.dp)
      .background(TRANSLUCENT, CircleShape)
      .semantics { contentDescription = "Move" }
      .pointerInput(player) {
        val reach = size.width / 2f
        fun steer(at: Offset) {
          val from = at - Offset(reach, reach)
          val far = hypot(from.x, from.y)
          knob = if (far > reach) from * (reach / far) else from
          // Ignores the small movements of a resting thumb.
          val still = far < reach * 0.15f
          player.moveX = if (still) 0f else knob.x / reach
          player.moveZ = if (still) 0f else knob.y / reach
        }
        awaitEachGesture {
          val down = awaitFirstDown()
          steer(down.position)
          while (true) {
            val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id }
            if (change == null || !change.pressed) break
            change.consume()
            steer(change.position)
          }
          steer(Offset(reach, reach))
        }
      },
    contentAlignment = Alignment.Center,
  ) {
    Box(
      Modifier.offset { IntOffset(knob.x.roundToInt(), knob.y.roundToInt()) }
        .size(56.dp)
        .background(TRANSLUCENT, CircleShape)
    )
  }
  Box(
    Modifier.align(Alignment.BottomEnd)
      .safeDrawingPadding()
      .padding(24.dp)
      .size(88.dp)
      .background(TRANSLUCENT, CircleShape)
      .semantics { contentDescription = "Jump" }
      // On touch rather than on release, which would feel late.
      .pointerInput(player) { awaitEachGesture { awaitFirstDown().also { player.jump() } } },
    contentAlignment = Alignment.Center,
  ) {
    BasicText("Jump", style = TextStyle(color = Color.White, fontSize = 16.sp))
  }
}
