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

@file:Suppress("GlobalCoroutineDispatchers")

package com.google.aetherux.render

import android.os.Handler
import android.os.Looper
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalContext
import com.google.aetherux.adapter.NavigationListener
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.atomic.AtomicBoolean
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException
import kotlinx.coroutines.CancellableContinuation
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout

/**
 * One agent tool (`useTool`) of the screen that shows, from the shared core's catalog
 * (`core/src/agent_tools.rs`).
 */
data class AgentTool(
  val name: String,
  /** The name agents see (`wire_name`, AE1098). */
  val wireName: String,
  val title: String,
  val description: String,
  /** Whether its `availability_guard` holds now. */
  val available: Boolean,
  /** `"foreground"` or `"background"`. */
  val executionScope: String,
  val readOnlyHint: Boolean,
  val consequentialHint: Boolean,
  val untrustedContentHint: Boolean,
  val exposedTo: List<String>,
  /** The tool's parameters, as the catalog JSON array. */
  val parametersJson: String,
)

/** Why an agent's call of a tool failed; the message is meant for the agent. */
class AgentToolException(message: String) : Exception(message)

/**
 * The agent tools of the screen the app shows, for the OS agent surface (the AppFunctions
 * `tools/scaffolder.py` generates, `AetherAppFunctions.kt`) or an in-app agent.
 *
 * The shown [UiViewportCanvas] attaches its screen; [tools] lists its tools with their current
 * availability, [addListener] follows changes (a screen change, a guard flipping), and [invoke]
 * runs a tool on that screen: the core maps the agent's argument names back to the author's, writes
 * the bound state keys and binds `$event = {args, agentInvoked}` to `on_execute`, which runs
 * through the normal action dispatcher; the call returns the tool's `result_expr`. A form-linked
 * tool without `autoSubmit` fills its form and returns once the user submitted it, as Chrome's
 * declarative WebMCP forms do.
 */
object AgentTools {
  /** How long a form-linked tool without `autoSubmit` waits for the user to submit its form. */
  const val FORM_SUBMIT_TIMEOUT_MS: Long = 5 * 60 * 1000L

  /** Notified with the full tool list on every change, on the main thread. */
  fun interface Listener {
    fun onToolsChanged(tools: List<AgentTool>)
  }

  private val listeners = CopyOnWriteArrayList<Listener>()
  @Volatile private var session: AgentToolSession? = null
  @Volatile private var lastTools: List<AgentTool> = emptyList()

  /** The tools of the screen that shows (empty when none shows). */
  fun tools(): List<AgentTool> = lastTools

  /** Adds [listener] and calls it with the current tools; returns a handle that removes it. */
  fun addListener(listener: Listener): AutoCloseable {
    listeners.add(listener)
    listener.onToolsChanged(lastTools)
    return AutoCloseable { listeners.remove(listener) }
  }

  /**
   * Runs tool [name] (its wire name, or its author name) with [argsJson] (a JSON object keyed by
   * wire names) on the screen that shows, and returns its result.
   *
   * @throws AgentToolException when no screen declares the tool, its guard does not hold, the
   *   arguments are invalid, or the user did not submit its form.
   */
  suspend fun invoke(name: String, argsJson: String): String =
    withContext(Dispatchers.Main.immediate) {
      val s = session ?: throw AgentToolException("No screen with agent tools is showing.")
      s.invoke(name, argsJson)
    }

  internal fun isActive(s: AgentToolSession): Boolean = session === s

  internal fun attach(s: AgentToolSession) {
    val previous = session
    if (previous != null && previous !== s) {
      previous.cancelPending("The screen changed.")
      previous.dispose()
    }
    session = s
    s.syncListener()
    s.refresh()
  }

  internal fun detach(s: AgentToolSession) {
    s.cancelPending("The screen closed.")
    s.dispose()
    if (session !== s) return
    session = null
    publish(emptyList())
  }

  internal fun sessionFor(stateStore: StateStore): AgentToolSession? = session?.takeIf {
    it.stateStore === stateStore
  }

  /** The form [formId] of [viewportState]'s screen was submitted by the user. */
  internal fun onFormSubmitted(viewportState: UiViewportState, formId: String) {
    session?.onFormSubmitted(viewportState, formId)
  }

  /** [viewportState]'s UPB tree generation advanced (a new screen replaced its previous root). */
  internal fun onViewportGenerationChanged(viewportState: UiViewportState) {
    if (Looper.myLooper() == Looper.getMainLooper()) {
      session?.onViewportGenerationChanged(viewportState)
    } else {
      Handler(Looper.getMainLooper()).post { session?.onViewportGenerationChanged(viewportState) }
    }
  }

  internal fun publish(tools: List<AgentTool>) {
    if (tools == lastTools) return
    lastTools = tools
    for (l in listeners) l.onToolsChanged(tools)
  }
}

/** A prepared call (`agent_tool_prepare_invocation`, format in `core/src/agent_tools.rs`). */
internal data class AgentToolInvocation(
  val ok: Boolean,
  val error: String = "",
  val tool: String = "",
  val eventJson: String = "",
  val fields: List<Pair<String, String>> = emptyList(),
  val awaitUserSubmit: Boolean = false,
  val formNodeId: String = "",
  val actions: List<ClientAction> = emptyList(),
)

/** A submitted form-linked tool (`agent_tool_submission`). */
internal data class AgentToolSubmission(
  val eventJson: String = "{}",
  val result: String = "",
  val actions: List<ClientAction> = emptyList(),
)

/** Decoders of the cursor buffers of `core/src/agent_tools.rs`. */
internal object AgentToolCodec {
  /** `agent_tools_catalog_encoded` (format in `core/src/agent_tools.rs`). */
  fun decodeCatalog(bytes: ByteArray?): List<AgentTool> {
    if (bytes == null || bytes.isEmpty()) return emptyList()
    return try {
      val c = UpbBinaryCursor(bytes)
      List(c.readInt().coerceAtLeast(0)) {
        AgentTool(
          name = c.readString(),
          wireName = c.readString(),
          title = c.readString(),
          description = c.readString(),
          available = c.readBool(),
          executionScope = c.readString(),
          readOnlyHint = c.readBool(),
          consequentialHint = c.readBool(),
          untrustedContentHint = c.readBool(),
          exposedTo = List(c.readInt().coerceAtLeast(0)) { c.readString() },
          parametersJson = c.readString(),
        )
      }
    } catch (e: RuntimeException) {
      Log.w("Malformed agent tool catalog from the core: ${e.message}")
      emptyList()
    }
  }

  fun decodeInvocation(bytes: ByteArray?): AgentToolInvocation {
    if (bytes == null || bytes.isEmpty()) {
      return AgentToolInvocation(ok = false, error = "The screen is not available.")
    }
    return try {
      val c = UpbBinaryCursor(bytes)
      val ok = c.readBool()
      val error = c.readString()
      if (!ok) return AgentToolInvocation(ok = false, error = error)
      val tool = c.readString()
      val event = c.readString()
      val fields = List(c.readInt().coerceAtLeast(0)) { c.readString() to c.readString() }
      val awaits = c.readBool()
      val form = c.readString()
      val actions = List(c.readInt().coerceAtLeast(0)) { ClientProtocolDecoder.readAction(c) }
      AgentToolInvocation(true, "", tool, event, fields, awaits, form, actions)
    } catch (e: RuntimeException) {
      Log.w("Malformed agent tool buffer from the core: ${e.message}")
      AgentToolInvocation(ok = false, error = "The tool could not be prepared.")
    }
  }

  fun decodeSubmission(bytes: ByteArray?): AgentToolSubmission {
    if (bytes == null || bytes.isEmpty()) return AgentToolSubmission()
    return try {
      val c = UpbBinaryCursor(bytes)
      val event = c.readString()
      val result = c.readString()
      val actions = List(c.readInt().coerceAtLeast(0)) { ClientProtocolDecoder.readAction(c) }
      AgentToolSubmission(event, result, actions)
    } catch (e: RuntimeException) {
      Log.w("Malformed agent tool submission from the core: ${e.message}")
      AgentToolSubmission()
    }
  }
}

/** One viewport source (root screen or a mounted `<LazyView>` sub-screen) in [AgentToolSession]. */
internal class AgentToolSource(
  val viewportState: UiViewportState,
  val stateStore: StateStore,
  var dispatch: (ClientAction, String) -> Unit,
  var onStateChanged: () -> Unit,
  var generation: Int = UpbTreeBridge.nativeTreeGeneration(viewportState.getRawHandleOrZero()),
)

/** One shown screen's tools: catalog refreshes, invocations, pending form submissions. */
internal class AgentToolSession(
  val viewportState: UiViewportState,
  internal val stateStore: StateStore,
  dispatch: (ClientAction, String) -> Unit,
  onStateChanged: () -> Unit,
) {
  private class PendingKey(val viewportState: UiViewportState, val formId: String) {
    override fun equals(other: Any?): Boolean =
      other is PendingKey && viewportState === other.viewportState && formId == other.formId

    override fun hashCode(): Int = 31 * System.identityHashCode(viewportState) + formId.hashCode()
  }

  private val rootSource = AgentToolSource(viewportState, stateStore, dispatch, onStateChanged)
  private val subSources = ArrayList<AgentToolSource>()
  private var listening = false
  private var disposed = false
  private val main = Handler(Looper.getMainLooper())
  private val scheduled = AtomicBoolean(false)
  private val tick = Runnable {
    scheduled.set(false)
    refresh()
  }
  /** Calls waiting for the user to submit a form, keyed by `(viewportState, formNodeId)`. */
  private val pending = HashMap<PendingKey, CancellableContinuation<Unit>>()

  val listener =
    object : StateStore.StateChangeListener {
      override fun onStateChanged(key: String, value: String) {
        if (scheduled.compareAndSet(false, true)) main.post(tick)
      }
    }

  private fun allSources(): List<AgentToolSource> =
    if (subSources.isEmpty()) listOf(rootSource)
    else
      buildList(1 + subSources.size) {
        add(rootSource)
        addAll(subSources)
      }

  internal fun syncListener() {
    val needed = !disposed && allSources().any { it.viewportState.agentToolsHasTools() }
    if (needed && !listening) {
      stateStore.registerListener(listener)
      listening = true
    } else if (!needed && listening) {
      stateStore.removeListener(listener)
      listening = false
    }
  }

  private fun syncGenerations(): Boolean {
    var changed = false
    for (src in allSources()) {
      val gen = UpbTreeBridge.nativeTreeGeneration(src.viewportState.getRawHandleOrZero())
      if (gen != src.generation) {
        src.generation = gen
        cancelPendingFor(src.viewportState, "The screen changed.")
        changed = true
      }
    }
    return changed
  }

  internal fun onViewportGenerationChanged(changedViewport: UiViewportState) {
    if (disposed || allSources().none { it.viewportState === changedViewport }) return
    syncGenerations()
    syncListener()
    if (AgentTools.isActive(this)) refresh()
  }

  /** Attaches a mounted `<LazyView>` sub-screen source in mount order; root wins on duplicates. */
  internal fun addSource(source: AgentToolSource): AutoCloseable {
    if (!disposed) {
      val existing = subSources.firstOrNull { it.viewportState === source.viewportState }
      if (existing != null) {
        existing.dispatch = source.dispatch
        existing.onStateChanged = source.onStateChanged
        syncGenerations()
        syncListener()
        if (AgentTools.sessionFor(stateStore) === this) refresh()
      } else {
        subSources.add(source)
        syncListener()
        if (AgentTools.sessionFor(stateStore) === this) refresh()
      }
    }
    return AutoCloseable { removeSource(source.viewportState) }
  }

  /** Detaches a `<LazyView>` sub-screen source and fails its waiting form calls. */
  internal fun removeSource(subViewport: UiViewportState) {
    if (subSources.removeAll { it.viewportState === subViewport }) {
      cancelPendingFor(subViewport, "The screen changed.")
      syncListener()
      if (AgentTools.sessionFor(stateStore) === this) refresh()
    }
  }

  /** Re-reads the catalog (guards evaluated against the store) and publishes changes. */
  fun refresh() {
    if (disposed) return
    syncGenerations()
    syncListener()
    if (!AgentTools.isActive(this)) return
    val seen = HashSet<String>()
    val merged = ArrayList<AgentTool>()
    for (src in allSources()) {
      if (!src.viewportState.agentToolsHasTools()) continue
      for (tool in
        AgentToolCodec.decodeCatalog(src.viewportState.agentToolsCatalogEncoded(src.stateStore))) {
        if (seen.add(tool.wireName)) merged.add(tool)
      }
    }
    AgentTools.publish(merged)
  }

  fun dispose() {
    disposed = true
    main.removeCallbacks(tick)
    if (listening) {
      stateStore.removeListener(listener)
      listening = false
    }
  }

  private fun selectSource(name: String): AgentToolSource {
    if (subSources.isEmpty()) return rootSource
    val seenWire = HashSet<String>()
    val catalogs =
      allSources().map { src ->
        val tools =
          if (src.viewportState.agentToolsHasTools()) {
            AgentToolCodec.decodeCatalog(src.viewportState.agentToolsCatalogEncoded(src.stateStore))
              .filter { seenWire.add(it.wireName) }
          } else {
            emptyList()
          }
        src to tools
      }
    catalogs
      .firstOrNull { (_, tools) -> tools.any { it.wireName == name } }
      ?.let {
        return it.first
      }
    catalogs
      .firstOrNull { (_, tools) -> tools.any { it.name == name } }
      ?.let {
        return it.first
      }
    return rootSource
  }

  private fun clearStaleFormDrafts(vpState: UiViewportState, fields: List<Pair<String, String>>) {
    if (fields.isEmpty()) return
    val vp = vpState.getRawHandleOrZero()
    if (vp == 0L) return
    val targetIds = fields.mapNotNullTo(HashSet()) { (id, _) -> id.takeIf { it.isNotEmpty() } }
    if (targetIds.isEmpty()) return
    fun walk(node: UpbNode) {
      if (!node.isValid) return
      val nodeId = node.id(vp)
      if (nodeId in targetIds) {
        val fieldName = node.formFieldNameStr(vp).ifEmpty { nodeId }
        vpState.registerFormField(node.owningFormId(vp), fieldName, null)
      }
      val count = node.childCount(vp)
      for (i in 0 until count) walk(node.child(vp, i))
    }
    walk(UpbBridge.rootNode(vp))
  }

  suspend fun invoke(name: String, argsJson: String): String {
    val src = selectSource(name)
    val prepared =
      AgentToolCodec.decodeInvocation(
        src.viewportState.agentToolPrepareInvocation(name, argsJson, src.stateStore)
      )
    if (!prepared.ok) throw AgentToolException(prepared.error)
    clearStaleFormDrafts(src.viewportState, prepared.fields)
    // The bound state keys are written; the screen's inputs read them.
    src.onStateChanged()
    if (prepared.awaitUserSubmit) return awaitSubmission(src, prepared)
    for ((i, action) in prepared.actions.withIndex()) {
      src.dispatch(action, "agent:${prepared.tool}:$i")
    }
    settle()
    return src.viewportState.agentToolEvaluateResult(
      prepared.tool,
      prepared.eventJson,
      src.stateStore,
    )
  }

  private suspend fun awaitSubmission(src: AgentToolSource, prepared: AgentToolInvocation): String {
    val key = PendingKey(src.viewportState, prepared.formNodeId)
    try {
      withTimeout(AgentTools.FORM_SUBMIT_TIMEOUT_MS) {
        suspendCancellableCoroutine<Unit> { cont ->
          pending
            .remove(key)
            ?.resumeWithException(AgentToolException("Superseded by a newer call."))
          pending[key] = cont
          cont.invokeOnCancellation { main.post { if (pending[key] === cont) pending.remove(key) } }
        }
      }
    } catch (e: kotlinx.coroutines.TimeoutCancellationException) {
      throw AgentToolException("The user did not submit the form in time.")
    }
    val submission =
      AgentToolCodec.decodeSubmission(
        src.viewportState.agentToolSubmission(prepared.tool, prepared.eventJson, src.stateStore)
      )
    if (submission.actions.isEmpty()) return submission.result
    for ((i, action) in submission.actions.withIndex()) {
      src.dispatch(action, "agent:${prepared.tool}:submit:$i")
    }
    settle()
    // The tool's own `execute` ran with the submitted arguments: its result, if it has one.
    return src.viewportState
      .agentToolEvaluateResult(prepared.tool, submission.eventJson, src.stateStore)
      .ifEmpty { submission.result }
  }

  fun onFormSubmitted(formId: String) = onFormSubmitted(viewportState, formId)

  fun onFormSubmitted(sourceViewport: UiViewportState, formId: String) {
    pending.remove(PendingKey(sourceViewport, formId))?.resume(Unit)
  }

  fun cancelPendingFor(sourceViewport: UiViewportState, reason: String) {
    val victims = ArrayList<CancellableContinuation<Unit>>()
    val it = pending.entries.iterator()
    while (it.hasNext()) {
      val entry = it.next()
      if (entry.key.viewportState === sourceViewport) {
        victims.add(entry.value)
        it.remove()
      }
    }
    for (c in victims) c.resumeWithException(AgentToolException(reason))
  }

  fun cancelPending(reason: String) {
    val all = pending.values.toList()
    pending.clear()
    for (c in all) c.resumeWithException(AgentToolException(reason))
  }

  /**
   * Lets the work the action scheduled (state drains, the next frame) run. Uses
   * `Dispatchers.Default` so Robolectric tests with a paused main looper (`AppFunctionTestRule`)
   * advance wall-clock delay and resume via an immediate `0ms` main-looper post.
   */
  private suspend fun settle() {
    withContext(Dispatchers.Default) { delay(SETTLE_MS) }
  }

  private companion object {
    const val SETTLE_MS = 16L
  }
}

internal val LocalAgentToolSession = staticCompositionLocalOf<AgentToolSession?> { null }

/**
 * Remembers and attaches the shown screen's [AgentToolSession] to [AgentTools] while this
 * composition lives; re-reads the catalog on every [layoutVersion].
 */
@Composable
internal fun rememberAgentToolSession(
  viewportState: UiViewportState,
  stateStore: StateStore,
  layoutVersion: Any?,
  dispatch: (ClientAction, String) -> Unit,
  onStateChanged: (() -> Unit)?,
): AgentToolSession {
  val currentDispatch = rememberUpdatedState(dispatch)
  val currentOnChange = rememberUpdatedState(onStateChanged)
  val session =
    remember(viewportState, stateStore, layoutVersion) {
      AgentToolSession(
        viewportState,
        stateStore,
        { action, key -> currentDispatch.value(action, key) },
        { currentOnChange.value?.invoke() },
      )
    }
  DisposableEffect(session) {
    AgentTools.attach(session)
    onDispose {
      session.dispose()
      AgentTools.detach(session)
    }
  }
  return session
}

/** Attaches a mounted `<LazyView>` sub-screen's agent tools to the active [AgentToolSession]. */
@Composable
internal fun LazyAgentToolsAttachment(
  viewportState: UiViewportState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
) {
  val rootSession = LocalAgentToolSession.current
  val coroutineScope = LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
  val activeNamespace = LocalActiveNamespace.current
  val currentContext = LocalContext.current
  val engine = LocalEngine.current
  val activePath = LocalActivePath.current
  val onStateChanged = LocalOnStateStoreChanged.current
  val currentLayoutCache = rememberUpdatedState(layoutCache)
  val currentNavListener = rememberUpdatedState(navigationListener)
  val currentScope = rememberUpdatedState(coroutineScope)
  val currentNamespace = rememberUpdatedState(activeNamespace)
  val currentCtx = rememberUpdatedState(currentContext)
  val currentEngine = rememberUpdatedState(engine)
  val currentPath = rememberUpdatedState(activePath)
  val currentOnChange = rememberUpdatedState(onStateChanged)
  DisposableEffect(viewportState, stateStore, rootSession) {
    if (McpAppGuestRegistry.isGuest(stateStore)) {
      return@DisposableEffect onDispose {}
    }
    val target = rootSession ?: AgentTools.sessionFor(stateStore)
    val handle =
      target?.addSource(
        AgentToolSource(
          viewportState = viewportState,
          stateStore = stateStore,
          dispatch = { action, key ->
            handleProtoAction(
              action = action,
              stateStore = stateStore,
              viewportState = viewportState,
              scope = currentScope.value,
              navigationListener = currentNavListener.value,
              layoutCache = currentLayoutCache.value,
              namespace = currentNamespace.value,
              context = currentCtx.value,
              onStateChanged = currentOnChange.value,
              engine = currentEngine.value,
              currentPath = currentPath.value,
              actionKey = key,
              userInitiated = false,
            )
          },
          onStateChanged = { currentOnChange.value?.invoke() },
        )
      )
    onDispose { handle?.close() }
  }
}
