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

package com.google.aetherux

import com.google.aetherux.render.LifecycleScopeRunner
import com.google.aetherux.render.LifecycleScopes
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.applySerializedLayout
import com.google.common.truth.Truth.assertThat
import com.google.common.truth.Truth.assertWithMessage
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** Lifecycle scopes (STATE_SEMANTICS.md §11.1) through the core's pass API and the dispatcher. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
@Config(sdk = [35], qualifiers = "w360dp-h640dp-xxhdpi")
class LifecycleScopesTest : UiViewportCanvasTestBase() {

  private sealed interface Guard {
    object Always : Guard

    data class Key(val key: String) : Guard

    /** Calls a function no evaluator knows (`lifecycle::VECTOR_ERROR_FUNCTION`). */
    object Error : Guard
  }

  private data class Vector(
    val name: String,
    val scopes: List<Triple<String, Int, Guard>>,
    /** Per pass: the truthy keys, and the `(kind, scope)` transitions it makes, in order. */
    val steps: List<Pair<Set<String>, List<Pair<Int, String>>>>,
  )

  private fun guardExpr(guard: Guard): com.google.api.expr.v1alpha1.Expr? =
    when (guard) {
      Guard.Always -> null
      is Guard.Key ->
        com.google.api.expr.v1alpha1.Expr.newBuilder()
          .setIdentExpr(com.google.api.expr.v1alpha1.Expr.Ident.newBuilder().setName(guard.key))
          .build()
      Guard.Error ->
        com.google.api.expr.v1alpha1.Expr.newBuilder()
          .setCallExpr(
            com.google.api.expr.v1alpha1.Expr.Call.newBuilder()
              .setFunction("__ae_lifecycle_vector_error")
          )
          .build()
    }

  private fun scope(
    id: String,
    depth: Int,
    guard: Guard,
    onMount: List<com.google.aetherux.protocol.Action> = emptyList(),
    onUnmount: List<com.google.aetherux.protocol.Action> = emptyList(),
  ): com.google.aetherux.protocol.LifecycleScope {
    val b =
      com.google.aetherux.protocol.LifecycleScope.newBuilder()
        .setId(id)
        .setDepth(depth)
        .addAllOnMount(onMount)
        .addAllOnUnmount(onUnmount)
    guardExpr(guard)?.let { b.setGuard(it) }
    return b.build()
  }

  private fun applyScreen(
    viewportState: com.google.aetherux.render.UiViewportState,
    stateStore: StateStore,
    screenId: String,
    scopes: List<com.google.aetherux.protocol.LifecycleScope>,
  ) {
    val screen =
      com.google.aetherux.protocol.UIScreen.newBuilder()
        .setScreenId(screenId)
        .setRoot(uiNode("root", nt("BOX")))
        .addAllLifecycleScopes(scopes)
        .build()
    applySerializedLayout(TestLinker.linked(screen), viewportState, stateStore)
  }

  /** Mirrors `core/src/lifecycle.rs::LIFECYCLE_VECTORS`, replayed through the real pass API. */
  @Test
  fun lifecycleScopesMatchTheSharedVectors() {
    val m = LifecycleScopes.KIND_MOUNT
    val u = LifecycleScopes.KIND_UNMOUNT
    val vectors =
      listOf(
        Vector(
          "load mounts shallowest first; an absent guard is always mounted",
          listOf(
            Triple("leaf", 2, Guard.Key("open")),
            Triple("screen", 0, Guard.Always),
            Triple("mid", 1, Guard.Key("open")),
          ),
          listOf(setOf("open") to listOf(m to "screen", m to "mid", m to "leaf")),
        ),
        Vector(
          "unmounts run deepest first and before mounts",
          listOf(
            Triple("screen", 0, Guard.Always),
            Triple("tab_a", 1, Guard.Key("a")),
            Triple("tab_a_row", 2, Guard.Key("a")),
            Triple("tab_b", 1, Guard.Key("b")),
          ),
          listOf(
            setOf("a") to listOf(m to "screen", m to "tab_a", m to "tab_a_row"),
            setOf("b") to listOf(u to "tab_a_row", u to "tab_a", m to "tab_b"),
            emptySet<String>() to listOf(u to "tab_b"),
          ),
        ),
        Vector(
          "a guard that fails to evaluate is false",
          listOf(Triple("screen", 0, Guard.Always), Triple("broken", 1, Guard.Error)),
          listOf(emptySet<String>() to listOf(m to "screen"), setOf("x") to emptyList()),
        ),
        Vector(
          "a pass that changes nothing returns nothing",
          listOf(Triple("panel", 0, Guard.Key("shown"))),
          listOf(
            emptySet<String>() to emptyList(),
            setOf("shown") to listOf(m to "panel"),
            setOf("shown") to emptyList(),
            emptySet<String>() to listOf(u to "panel"),
            emptySet<String>() to emptyList(),
          ),
        ),
        Vector(
          "one depth keeps declaration order",
          listOf(Triple("first", 1, Guard.Key("k")), Triple("second", 1, Guard.Key("k"))),
          listOf(
            setOf("k") to listOf(m to "first", m to "second"),
            emptySet<String>() to listOf(u to "first", u to "second"),
          ),
        ),
      )
    for ((n, v) in vectors.withIndex()) {
      val viewportState = trustedViewportState()
      val stateStore = StateStore()
      try {
        applyScreen(
          viewportState,
          stateStore,
          "lifecycle_vector_$n",
          v.scopes.map { (id, depth, guard) -> scope(id, depth, guard) },
        )
        val keys = v.scopes.mapNotNull { (it.third as? Guard.Key)?.key }.toSet()
        for ((step, pair) in v.steps.withIndex()) {
          val (truthy, want) = pair
          for (k in keys) stateStore.setState(k, if (k in truthy) "true" else "")
          val got =
            LifecycleScopes.decode(viewportState.lifecyclePass(stateStore)).map {
              it.kind to it.scopeId
            }
          assertWithMessage("vector '${v.name}' step $step").that(got).isEqualTo(want)
        }
      } finally {
        viewportState.close()
      }
    }
  }

  /**
   * The settle loop runs mount actions synchronously and in order (a typed command, then a script),
   * re-evaluates the guards their writes changed, runs unmount commands when a guard turns false,
   * and on leave runs only the teardown scripts.
   */
  @Test
  fun settleRunsScopeActionsInsideTheTransaction() {
    val viewportState = trustedViewportState()
    val stateStore = StateStore()
    val scope = kotlinx.coroutines.CoroutineScope(kotlinx.coroutines.Job())
    fun script(code: String) =
      com.google.aetherux.protocol.Action.newBuilder().setScriptPayload(code).build()
    try {
      applyScreen(
        viewportState,
        stateStore,
        "lifecycle_settle",
        listOf(
          // The screen's mount writes `open`, which mounts the dialog in the next pass.
          scope(
            "screen",
            0,
            Guard.Always,
            onMount =
              listOf(
                protoAction("", setStateCmd("open", "true")),
                script("Aether.state.order = (Aether.state.order || '') + 'screen;';"),
              ),
            onUnmount = listOf(script("Aether.state.torn = 'screen';")),
          ),
          scope(
            "Dialog_0",
            1,
            Guard.Key("open"),
            onMount =
              listOf(
                script("Aether.state.order = (Aether.state.order || '') + 'dialog;';"),
                protoAction("", setStateCmd("draft", "typed")),
              ),
            onUnmount =
              listOf(
                script("Aether.state.dialog_torn = 'yes';"),
                protoAction("", setStateCmd("draft", "")),
              ),
          ),
        ),
      )
      val runner =
        LifecycleScopeRunner(
          viewportState = viewportState,
          stateStore = stateStore,
          engine = null,
          scope = scope,
          context = null,
          layoutCache = null,
          navigationListener = null,
        )

      assertThat(runner.settle()).isTrue()
      assertThat(stateStore.getState("order")).isEqualTo("screen;dialog;")
      assertThat(stateStore.getState("draft")).isEqualTo("typed")
      assertThat(runner.settle()).isFalse()

      stateStore.setState("open", "")
      assertThat(runner.settle()).isTrue()
      assertThat(stateStore.getState("dialog_torn")).isEqualTo("yes")
      assertThat(stateStore.getState("draft")).isEqualTo("")

      stateStore.setState("open", "true")
      stateStore.setState("dialog_torn", "")
      assertThat(runner.settle()).isTrue()
      assertThat(stateStore.getState("draft")).isEqualTo("typed")

      runner.leave()
      assertThat(stateStore.getState("dialog_torn")).isEqualTo("yes")
      assertThat(stateStore.getState("torn")).isEqualTo("screen")
      // Leaving runs teardowns only: the dialog's reset command did not run.
      assertThat(stateStore.getState("draft")).isEqualTo("typed")
    } finally {
      viewportState.close()
    }
  }

  /**
   * Re-applying a screen (a revisit takes the cached template archetype) mounts its scopes again.
   */
  @Test
  fun aRevisitedScreenMountsItsScopesAgain() {
    val viewportState = trustedViewportState()
    val stateStore = StateStore()
    try {
      val scopes = listOf(scope("screen", 0, Guard.Always))
      applyScreen(viewportState, stateStore, "lifecycle_revisit", scopes)
      assertThat(LifecycleScopes.decode(viewportState.lifecyclePass(stateStore))).hasSize(1)
      applyScreen(viewportState, stateStore, "lifecycle_revisit", scopes)
      val again = LifecycleScopes.decode(viewportState.lifecyclePass(stateStore))
      assertThat(again.map { it.kind to it.scopeId })
        .containsExactly(LifecycleScopes.KIND_MOUNT to "screen")
    } finally {
      viewportState.close()
    }
  }

  /**
   * `ScreenTimers` (STATE_SEMANTICS.md §11.2): an id replaces, an empty id is anonymous, leaving
   * ends all.
   */
  @Test
  fun screenTimersReplaceByIdAndEndWithTheScreen() {
    val store = StateStore()
    val first = kotlinx.coroutines.Job()
    val second = kotlinx.coroutines.Job()
    val anonymous = kotlinx.coroutines.Job()
    com.google.aetherux.render.ScreenTimers.put(store, "poll", first)
    com.google.aetherux.render.ScreenTimers.put(store, "poll", second)
    assertThat(first.isCancelled).isTrue()
    assertThat(second.isCancelled).isFalse()
    com.google.aetherux.render.ScreenTimers.put(store, "", anonymous)
    com.google.aetherux.render.ScreenTimers.cancel(store, "")
    assertThat(anonymous.isCancelled).isFalse()
    com.google.aetherux.render.ScreenTimers.cancel(store, "poll")
    assertThat(second.isCancelled).isTrue()
    com.google.aetherux.render.ScreenTimers.cancelAll(store)
    assertThat(anonymous.isCancelled).isTrue()
  }
}
