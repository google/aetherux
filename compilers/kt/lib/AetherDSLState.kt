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

@file:Suppress("WildcardImport", "PackageName", "UNUSED_PARAMETER", "UNUSED_VARIABLE")

package com.google.aetherux.dsl

import com.google.aetherux.literal.AetherLiterals
import com.google.aetherux.protocol.*
import com.google.api.expr.v1alpha1.Constant
import com.google.api.expr.v1alpha1.Expr
import kotlin.reflect.KProperty

// State variables, property delegation and queries.

// =========================================================================
// STATE VARIABLES & PROPERTY DELEGATION
// =========================================================================

open class StateVariable(val key: String) : AetherExpression() {
  override fun toProtoAST(): Expr {
    val fullKey =
      if (
        key.startsWith("state.") ||
          key.startsWith("sys.") ||
          key.startsWith("item.") ||
          key.startsWith("session.") ||
          key.startsWith("storage.") ||
          key.startsWith("entities.") ||
          key.startsWith("_errors.") ||
          key.startsWith("_touched.")
      ) {
        key
      } else if (key.isEmpty()) {
        "state"
      } else {
        "state.$key"
      }
    val ident = Expr.Ident.newBuilder().setName(fullKey)
    return Expr.newBuilder().setIdentExpr(ident).build()
  }

  override fun serializeForLegacy(): String =
    if (
      key.startsWith("state.") ||
        key.startsWith("sys.") ||
        key.startsWith("item.") ||
        key.startsWith("session.") ||
        key.startsWith("storage.") ||
        key.startsWith("entities.") ||
        key.startsWith("_errors.") ||
        key.startsWith("_touched.")
    ) {
      key
    } else if (key.isEmpty()) {
      "state"
    } else {
      "state.$key"
    }

  operator fun get(field: String): StateVariable =
    StateVariable(if (key.isEmpty()) field else "$key.$field")

  fun forEach(action: (StateVariable) -> Unit) {
    action(StateVariable("item"))
  }

  fun filter(predicate: (StateVariable) -> Any): StateVariable = this

  fun reduce(
    reducer: (acc: StateVariable, item: StateVariable) -> AetherExpression
  ): AetherExpression {
    val acc = StateVariable("__acc")
    val item = StateVariable("__item")
    val step = reducer(acc, item)
    val comp =
      Expr.Comprehension.newBuilder()
        .setIterRange(this.toProtoAST())
        .setIterVar("__item")
        .setAccuVar("__acc")
        .setAccuInit(Expr.newBuilder().setConstExpr(Constant.newBuilder().setInt64Value(0)).build())
        .setLoopStep(step.toProtoAST())
        .setLoopCondition(
          Expr.newBuilder().setConstExpr(Constant.newBuilder().setBoolValue(true)).build()
        )
        .setResult(Expr.newBuilder().setIdentExpr(Expr.Ident.newBuilder().setName("__acc")).build())
    return ComprehensionExpr(comp.build())
  }

  fun fold(
    initial: AetherExpression,
    reducer: (acc: StateVariable, item: StateVariable) -> AetherExpression,
  ): AetherExpression {
    val acc = StateVariable("__acc")
    val item = StateVariable("__item")
    val step = reducer(acc, item)
    val comp =
      Expr.Comprehension.newBuilder()
        .setIterRange(this.toProtoAST())
        .setIterVar("__item")
        .setAccuVar("__acc")
        .setAccuInit(initial.toProtoAST())
        .setLoopStep(step.toProtoAST())
        .setLoopCondition(
          Expr.newBuilder().setConstExpr(Constant.newBuilder().setBoolValue(true)).build()
        )
        .setResult(Expr.newBuilder().setIdentExpr(Expr.Ident.newBuilder().setName("__acc")).build())
    return ComprehensionExpr(comp.build())
  }
}

class MutableState<T>(key: String, val initialValue: T? = null) : StateVariable(key) {
  operator fun getValue(thisRef: Any?, property: KProperty<*>): T {
    @Suppress("UNCHECKED_CAST")
    return (initialValue ?: this) as T
  }

  operator fun setValue(thisRef: Any?, property: KProperty<*>, value: T) {
    // Mutation lowerings handled at compile time via AST extraction
  }
}

class SystemVariable(val key: String) : AetherExpression() {
  override fun toProtoAST(): Expr {
    val ident = Expr.Ident.newBuilder().setName("sys.$key")
    return Expr.newBuilder().setIdentExpr(ident).build()
  }

  override fun serializeForLegacy(): String = "sys.$key"
}

// State factory functions
fun <T> rememberState(key: String, default: T): MutableState<T> {
  if (default != null) {
    AetherRegistry.registeredStateVars[key] = default
  }
  return MutableState(key, default)
}

fun <T> rememberState(default: T): MutableState<T> {
  return MutableState("", default)
}

fun <T> rememberSessionState(key: String, default: T): MutableState<T> {
  if (default != null) {
    AetherRegistry.registeredStateVars["session.$key"] = default
  }
  return MutableState("session.$key", default)
}

fun <T> rememberSessionState(default: T): MutableState<T> {
  return MutableState("session.", default)
}

fun <T> rememberStorageState(key: String, default: T): MutableState<T> {
  if (default != null) {
    AetherRegistry.registeredStateVars["storage.$key"] = default
  }
  return MutableState("storage.$key", default)
}

fun <T> rememberStorageState(default: T): MutableState<T> {
  return MutableState("storage.", default)
}

fun <T> mutableStateOf(value: T): MutableState<T> = MutableState("", value)

fun mutableIntStateOf(value: Int): MutableState<Int> = MutableState("", value)

fun mutableFloatStateOf(value: Float): MutableState<Float> = MutableState("", value)

fun mutableDoubleStateOf(value: Double): MutableState<Double> = MutableState("", value)

fun mutableLongStateOf(value: Long): MutableState<Long> = MutableState("", value)

fun <T> mutableStateListOf(vararg elements: T): MutableList<T> = elements.toMutableList()

inline fun <T> remember(calculation: () -> T): T = calculation()

inline fun <T> rememberSaveable(vararg inputs: Any?, calculation: () -> T): T = calculation()

open class AnimatedState<T>(val value: T) {
  operator fun getValue(thisRef: Any?, property: KProperty<*>): T = value
}

fun animateFloatAsState(
  targetValue: Float,
  animationSpec: AnimationSpec? = null,
  label: String = "FloatAnimation",
): AnimatedState<Float> = AnimatedState(targetValue)

fun animateDpAsState(
  targetValue: DpValue,
  animationSpec: AnimationSpec? = null,
  label: String = "DpAnimation",
): AnimatedState<DpValue> = AnimatedState(targetValue)

fun animateIntAsState(
  targetValue: Int,
  animationSpec: AnimationSpec? = null,
  label: String = "IntAnimation",
): AnimatedState<Int> = AnimatedState(targetValue)

fun animateColorAsState(
  targetValue: Color,
  animationSpec: AnimationSpec? = null,
  label: String = "ColorAnimation",
): AnimatedState<Color> = AnimatedState(targetValue)

fun rememberSaveable(key: String, initial: Any? = null): StateVariable {
  if (!key.startsWith("item.") && initial != null) {
    AetherRegistry.registeredStateVars["session.$key"] = initial
  }
  return StateVariable("session.$key")
}

fun rememberPersistentState(key: String, initial: Any? = null): StateVariable {
  if (!key.startsWith("item.") && initial != null) {
    AetherRegistry.registeredStateVars["storage.$key"] = initial
  }
  return StateVariable("storage.$key")
}

fun rememberStorage(key: String, initial: Any? = null): StateVariable =
  rememberPersistentState(key, initial)

fun rememberExperiment(flagName: String, defaultValue: Boolean = false): StateVariable =
  StateVariable("sys.experiments.$flagName")

fun <T> rememberExperiment(flagName: String, defaultValue: T): StateVariable =
  StateVariable("sys.experiments.$flagName")

fun rememberSystemState(key: String): SystemVariable = SystemVariable(key)

fun rememberAuth(): AuthHandle = AuthHandle()

fun useAuth(): AuthHandle = AuthHandle()

fun rememberNotifications(): NotificationsHandle = NotificationsHandle()

fun useNotifications(): NotificationsHandle = NotificationsHandle()

class QueryBuilder {
  var fetchUrl: Any = ""
  var staleTimeMs: Long = 0L
  var tags: List<String> = emptyList()
  var appendKey: String = ""
  var cursorKey: String = ""
  var maxRetries: Int = 0
  var retryBackoffMs: Long = 1000L
  var persistMode: Int = 0
}

class QueryMutate(val queryId: String) {
  fun append(value: Map<String, Any>): AetherAction =
    setState(queryId, RawIdentifier("state.$queryId + [${toJsonString(value)}]"))

  fun prepend(value: Map<String, Any>): AetherAction =
    setState(queryId, RawIdentifier("[${toJsonString(value)}] + state.$queryId"))

  fun update(id: String, value: Map<String, Any>): AetherAction =
    setState(
      queryId,
      RawIdentifier("state.${queryId}.map(item, item.id == '$id' ? ${toJsonString(value)} : item)"),
    )

  fun remove(id: String): AetherAction =
    setState(queryId, RawIdentifier("state.${queryId}.filter(item, item.id != '$id')"))

  fun set(value: List<Map<String, Any>>): AetherAction =
    setState(queryId, ConstantValue(AetherLiterals.fromValue(value)))
}

fun rememberQuery(id: String, block: QueryBuilder.() -> Unit): QueryHandle {
  val b = QueryBuilder()
  b.block()
  val res =
    ResourceVariable(
      id = id,
      fetchUrl = b.fetchUrl.toString(),
      staleTimeMs = b.staleTimeMs,
      tags = b.tags,
      appendKey = b.appendKey,
      cursorKey = b.cursorKey,
      maxRetries = b.maxRetries,
      retryBackoffMs = b.retryBackoffMs,
      persistMode = b.persistMode,
    )
  AetherRegistry.registeredResources.add(res)
  return QueryHandle(
    data = "state.$id",
    loading = "state.${id}_loading",
    error = "state.${id}_error",
    mutate = QueryMutate(id),
  )
}

fun rememberQuery(id: String, fetchUrl: Any, staleTimeMs: Long = 0L): QueryHandle =
  rememberQuery(id) {
    this.fetchUrl = fetchUrl
    this.staleTimeMs = staleTimeMs
  }

fun useQuery(id: String, fetchUrl: Any, staleTimeMs: Long = 0L): QueryHandle =
  rememberQuery(id) {
    this.fetchUrl = fetchUrl
    this.staleTimeMs = staleTimeMs
  }

fun rememberEntity(
  entityType: String,
  id: Any = "",
  options: Map<String, Any?> = emptyMap(),
): EntityHandle = EntityHandle(data = "entities.$entityType", entityType = entityType, id = id)

/**
 * An entity set: the list fetched from [fetchUrl] is normalized into the entity store, each row
 * under `entityType:<row id>`, and [setId] lists those keys. [entityType] is required (no client
 * infers a type) and must be a string literal without ':'.
 */
fun rememberEntitySet(
  setId: String,
  fetchUrl: Any,
  entityType: String,
  staleTimeMs: Long = 0L,
): EntitySetHandle =
  EntitySetHandle(
    items = "state.$setId",
    isRefreshing = "state.${setId}_loading",
    error = "state.${setId}_error",
    hasMore = "state.${setId}_has_more",
    refetch = "fetchResource(\"$setId\")",
    fetchNextPage = "fetchResource(\"$setId\")",
  )

// =========================================================================
// WEBMCP / AGENT TOOLS & MCP APP GUEST STATE
// =========================================================================

/**
 * Declares a single parameter schema entry for [rememberTool] / [useTool].
 *
 * [bind] may be either a state key string or a [StateVariable] / `by rememberState(...)` property
 * reference; the compiler resolves it to the bound state variable.
 */
data class ToolParam(
  val type: String = "string",
  val description: String = "",
  val required: Boolean = false,
  val bind: Any? = null,
  val enumValues: List<String> = emptyList(),
  val pattern: String = "",
  val properties: Map<String, Any?> = emptyMap(),
)

/**
 * Declares a WebMCP / native agent tool (`UIScreen.agent_tools`) on the enclosing screen.
 *
 * Lowered at compile time to canonical `useTool(name, { ... })` so Kotlin Compose screens get
 * identical wire-name hashing, description humanization, form control harvesting, CEL `available`
 * guards, `AE1098`–`AE1100` diagnostics, and value-returning `execute` semantics as TSX screens.
 */
fun rememberTool(
  name: String,
  description: String = "",
  title: String = "",
  params: Map<String, Any?> = emptyMap(),
  parameters: Map<String, Any?> = emptyMap(),
  form: String? = null,
  autoSubmit: Boolean = false,
  available: Any? = null,
  readOnly: Boolean = false,
  consequential: Boolean = false,
  untrustedContent: Boolean = false,
  exposedTo: Any? = null,
  scope: Any? = null,
  result: Any? = null,
  execute: ((Map<String, Any?>) -> Any?)? = null,
) {}

fun useTool(
  name: String,
  description: String = "",
  title: String = "",
  params: Map<String, Any?> = emptyMap(),
  parameters: Map<String, Any?> = emptyMap(),
  form: String? = null,
  autoSubmit: Boolean = false,
  available: Any? = null,
  readOnly: Boolean = false,
  consequential: Boolean = false,
  untrustedContent: Boolean = false,
  exposedTo: Any? = null,
  scope: Any? = null,
  result: Any? = null,
  execute: ((Map<String, Any?>) -> Any?)? = null,
) {}

/** Reactive guest state namespace (`mcp.*`) populated by the MCP App host bridge. */
class McpAppGuestState(
  val input: StateVariable = StateVariable("mcp.input"),
  val result: StateVariable = StateVariable("mcp.result"),
  val hostContext: StateVariable = StateVariable("mcp.hostContext"),
  val active: StateVariable = StateVariable("mcp.active"),
  val isStreaming: StateVariable = StateVariable("mcp.isStreaming"),
  val cancelled: StateVariable = StateVariable("mcp.cancelled"),
) : StateVariable("mcp")

val mcp: McpAppGuestState = McpAppGuestState()

fun rememberMcpApp(): McpAppGuestState = mcp

fun useMcpApp(): McpAppGuestState = mcp
