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
import kotlin.reflect.KProperty

// =========================================================================
// CORE ANNOTATIONS
// =========================================================================

@Target(
  AnnotationTarget.CLASS,
  AnnotationTarget.FUNCTION,
  AnnotationTarget.PROPERTY,
  AnnotationTarget.TYPE,
)
@Retention(AnnotationRetention.RUNTIME)
annotation class Composable

@Target(AnnotationTarget.FUNCTION, AnnotationTarget.CLASS, AnnotationTarget.FILE)
@Retention(AnnotationRetention.RUNTIME)
annotation class Screen(
  val id: String = "",
  val title: String = "",
  val description: String = "",
  val lang: String = "",
  val dir: String = "",
  val trusted: Boolean = true,
)

@Target(AnnotationTarget.FILE)
@Retention(AnnotationRetention.RUNTIME)
@Repeatable
annotation class Import(vararg val paths: String)

@Target(AnnotationTarget.CLASS, AnnotationTarget.FUNCTION)
@Retention(AnnotationRetention.RUNTIME)
annotation class Remotable

@Target(AnnotationTarget.FUNCTION)
@Retention(AnnotationRetention.RUNTIME)
annotation class AetherNativeView(val component: String = "")

/**
 * Declares MCP App producer metadata (`UIScreen.mcp_app_meta` and `_meta.ui` in MCP
 * `resources/list` / `resources/read`) on a `@Screen` composable or file.
 */
@Target(AnnotationTarget.FUNCTION, AnnotationTarget.CLASS, AnnotationTarget.FILE)
@Retention(AnnotationRetention.RUNTIME)
annotation class McpApp(
  val uri: String = "",
  val prefersBorder: Boolean = false,
  val domain: String = "",
  val visibility: Array<String> = [],
  val permissions: Array<String> = [],
  val csp: McpAppCsp = McpAppCsp(),
  val entrypoints: Array<McpAppEntrypoint> = [],
)

@Target(AnnotationTarget.FUNCTION, AnnotationTarget.CLASS, AnnotationTarget.FILE)
@Retention(AnnotationRetention.RUNTIME)
annotation class McpAppMeta(
  val uri: String = "",
  val prefersBorder: Boolean = false,
  val domain: String = "",
  val visibility: Array<String> = [],
  val permissions: Array<String> = [],
  val csp: McpAppCsp = McpAppCsp(),
  val entrypoints: Array<McpAppEntrypoint> = [],
)

@Retention(AnnotationRetention.RUNTIME)
annotation class McpAppCsp(
  val connectDomains: Array<String> = [],
  val resourceDomains: Array<String> = [],
  val frameDomains: Array<String> = [],
  val baseUriDomains: Array<String> = [],
)

@Retention(AnnotationRetention.RUNTIME)
annotation class McpAppEntrypoint(
  val type: String = "inline",
  val title: String = "",
  val icon: String = "",
  val name: String = "",
  val description: String = "",
  val visibility: Array<String> = ["model", "app"],
)

enum class McpAppFormat(val value: String) {
  Auto("auto"),
  Aether("aether"),
  Html("html"),
}

enum class McpAppDisplayMode(val value: String) {
  Inline("inline"),
  Fullscreen("fullscreen"),
  Pip("pip"),
}

enum class ToolScope(val value: String) {
  Foreground("foreground"),
  Background("background"),
  Model("model"),
  App("app"),
}

// =========================================================================
// ENUMS & CONFIGURATIONS
// =========================================================================

enum class ComponentVariant {
  Unspecified,
  Primary,
  Secondary,
  Outline,
  Ghost,
  Destructive;

  fun toProto(): com.google.aetherux.protocol.ComponentVariant =
    when (this) {
      Unspecified -> com.google.aetherux.protocol.ComponentVariant.COMPONENT_VARIANT_UNSPECIFIED
      Primary -> com.google.aetherux.protocol.ComponentVariant.COMPONENT_VARIANT_PRIMARY
      Secondary -> com.google.aetherux.protocol.ComponentVariant.COMPONENT_VARIANT_SECONDARY
      Outline -> com.google.aetherux.protocol.ComponentVariant.COMPONENT_VARIANT_OUTLINE
      Ghost -> com.google.aetherux.protocol.ComponentVariant.COMPONENT_VARIANT_GHOST
      Destructive -> com.google.aetherux.protocol.ComponentVariant.COMPONENT_VARIANT_DESTRUCTIVE
    }
}

enum class ComponentSize {
  Unspecified,
  ExtraSmall,
  Small,
  Medium,
  Large,
  ExtraLarge;

  companion object {
    val Xs = ExtraSmall
    val Sm = Small
    val Md = Medium
    val Lg = Large
    val Xl = ExtraLarge
  }

  fun toProto(): com.google.aetherux.protocol.ComponentSize =
    when (this) {
      Unspecified -> com.google.aetherux.protocol.ComponentSize.COMPONENT_SIZE_UNSPECIFIED
      ExtraSmall -> com.google.aetherux.protocol.ComponentSize.COMPONENT_SIZE_XS
      Small -> com.google.aetherux.protocol.ComponentSize.COMPONENT_SIZE_SM
      Medium -> com.google.aetherux.protocol.ComponentSize.COMPONENT_SIZE_MD
      Large -> com.google.aetherux.protocol.ComponentSize.COMPONENT_SIZE_LG
      ExtraLarge -> com.google.aetherux.protocol.ComponentSize.COMPONENT_SIZE_XL
    }
}

enum class AnimateProperty {
  Transform,
  Background,
  BorderRadius,
  Border,
  Shadow,
  Opacity,
  TextColor,
  FontSize,
}

sealed class AnimationSpec {
  data class Tween(val durationMs: Int, val easing: String = "ease-in-out") : AnimationSpec()

  data class Spring(val damping: Float = 0.75f, val stiffness: Float = 300f) : AnimationSpec()
}

sealed class InfiniteEffect {
  data class Shimmer(val startColor: String, val endColor: String) : InfiniteEffect()
}

enum class LayoutDirection(val value: String) {
  Ltr("ltr"),
  Rtl("rtl"),
  Auto("auto"),
}

class ProvidedValue<T>(val local: ProvidableCompositionLocal<T>, val value: T)

class ProvidableCompositionLocal<T>(val defaultVal: T? = null) {
  val current: T
    @Suppress("UNCHECKED_CAST") get() = defaultVal as T

  infix fun provides(value: T): ProvidedValue<T> = ProvidedValue(this, value)
}

val LocalLayoutDirection = ProvidableCompositionLocal(LayoutDirection.Ltr)

class LocaleListCompat private constructor(val tags: String = "") {
  fun toLanguageTags(): String = tags

  fun isEmpty(): Boolean = tags.isEmpty()

  operator fun get(index: Int): java.util.Locale =
    java.util.Locale.forLanguageTag(tags.split(',').getOrElse(index) { "" }.trim())

  companion object {
    fun forLanguageTags(list: String?): LocaleListCompat = LocaleListCompat(list ?: "")

    fun getEmptyLocaleList(): LocaleListCompat = LocaleListCompat("")
  }
}

class Configuration {
  val locales: LocaleListCompat = LocaleListCompat.getEmptyLocaleList()
}

val LocalConfiguration = ProvidableCompositionLocal(Configuration())

object AppCompatDelegate {
  fun getApplicationLocales(): LocaleListCompat = LocaleListCompat.getEmptyLocaleList()

  /** The first tag of the list is the app locale; an empty list resets to the device default. */
  fun setApplicationLocales(locales: LocaleListCompat): AetherAction =
    setLocale(locales.tags.substringBefore(',').trim())
}

@Composable
fun CompositionLocalProvider(vararg values: ProvidedValue<*>, content: @Composable () -> Unit) {
  content()
}

/**
 * Generated / catalog-backed string and plural resource namespaces (Compose Multiplatform `Res` and
 * Android `R`).
 */
@Suppress("ClassName")
object Res {
  object string

  object plurals
}

@Suppress("ClassName")
object R {
  object string

  object plurals
}

/**
 * Resolves a localized string resource from `UIScreen.messages` by resource key or
 * `Res.string.<id>` / `R.string.<id>`, lowering at compile time to `formatMessage(key, { ... })`.
 */
fun stringResource(id: Any, vararg formatArgs: Any?): String = id.toString()

/**
 * Resolves a CLDR pluralized string resource from `UIScreen.messages` by resource key or
 * `Res.plurals.<id>` / `R.plurals.<id>`, lowering at compile time to `formatMessage(key, { count:
 * countExpr, ... })`.
 */
fun pluralStringResource(id: Any, count: Number, vararg formatArgs: Any?): String = id.toString()

// =========================================================================
// UTILITY HELPERS
// =========================================================================

fun stripQuotes(s: String): String {
  val trimmed = s.trim()
  if (trimmed.startsWith("\"\"\"") && trimmed.endsWith("\"\"\"")) {
    return trimmed.substring(3, trimmed.length - 3)
  }
  if (!trimmed.contains(" + ") && !trimmed.contains(" ? ")) {
    if (
      (trimmed.startsWith("\"") && trimmed.endsWith("\"")) ||
        (trimmed.startsWith("'") && trimmed.endsWith("'"))
    ) {
      return trimmed.substring(1, trimmed.length - 1)
    }
  }
  return s
}

fun toJsonString(value: Any?): String {
  return when (value) {
    null -> "null"
    is String -> "\"$value\""
    is Number,
    is Boolean -> value.toString()
    is Map<*, *> -> {
      val entries = value.entries.map { "\"${it.key}\":${toJsonString(it.value)}" }
      "{" + entries.joinToString(",") + "}"
    }
    is List<*> -> {
      val items = value.map { toJsonString(it) }
      "[" + items.joinToString(",") + "]"
    }
    else -> "\"${value.toString()}\""
  }
}

/**
 * The `LiteralValue` of Kotlin literal source text. Delegates to the toolchain's one converter,
 * [AetherLiterals.fromSourceText]: a quoted string stays a string (`"\"007\""` is the string
 * `007`), unquoted `true`/`false`/`null`/number literals are typed. For runtime values use
 * [AetherLiterals.fromValue], which never re-parses strings.
 */
fun strToLiteralValue(s: String): com.google.aetherux.protocol.LiteralValue =
  AetherLiterals.fromSourceText(s)

data class ResourceVariable(
  val id: String,
  val fetchUrl: String,
  val staleTimeMs: Long = 0L,
  val revalidateOnFocus: Boolean = false,
  val loadingKey: String = "",
  val errorKey: String = "",
  val tags: List<String> = emptyList(),
  val appendKey: String = "",
  val cursorKey: String = "",
  val maxRetries: Int = 0,
  val retryBackoffMs: Long = 0L,
  val persistMode: Int = 0,
  val enabled: Boolean = true,
)

data class EntitySetMeta(
  val setId: String,
  val isRefreshing: String,
  val error: String,
  val hasMore: String,
  val refetch: String,
  val fetchNextPage: String,
)

class EntitySetHandle(
  val items: String,
  val isRefreshing: String,
  val error: String,
  val hasMore: String,
  val refetch: String,
  val fetchNextPage: String,
) {
  operator fun component1(): StateVariable = StateVariable(items)

  operator fun component2(): EntitySetMeta =
    EntitySetMeta(items, isRefreshing, error, hasMore, refetch, fetchNextPage)

  operator fun getValue(thisRef: Any?, property: KProperty<*>): StateVariable = StateVariable(items)
}

data class QueryMeta(
  val id: String,
  val loading: String,
  val error: String,
  val mutate: QueryMutate,
)

class QueryHandle(
  val data: String,
  val loading: String,
  val error: String,
  val mutate: QueryMutate,
) {
  operator fun component1(): String = data

  operator fun component2(): QueryMeta = QueryMeta(data, loading, error, mutate)
}

class EntityUpdater(val entityType: String, val id: Any) {
  operator fun invoke(vararg fields: Pair<String, Any?>, rollbackId: String = ""): AetherAction =
    CommandAction(Command.getDefaultInstance())
}

class EntityRemover(val entityType: String, val id: Any) {
  operator fun invoke(rollbackId: String = ""): AetherAction =
    CommandAction(Command.getDefaultInstance())
}

class EntityHandle(val data: String, val entityType: String = "", val id: Any = "") {
  operator fun component1(): StateVariable = StateVariable(data)

  operator fun component2(): EntityUpdater = EntityUpdater(entityType, id)

  operator fun component3(): EntityRemover = EntityRemover(entityType, id)

  operator fun getValue(thisRef: Any?, property: KProperty<*>): StateVariable = StateVariable(data)
}

class AuthAccountHandle(
  val id: StateVariable = StateVariable("sys.auth.account.id"),
  val email: StateVariable = StateVariable("sys.auth.account.email"),
  val displayName: StateVariable = StateVariable("sys.auth.account.displayName"),
  val avatarUrl: StateVariable = StateVariable("sys.auth.account.avatarUrl"),
) : StateVariable("sys.auth.account")

class AuthHandle(
  val status: StateVariable = StateVariable("sys.auth.status"),
  val account: AuthAccountHandle = AuthAccountHandle(),
  val accounts: StateVariable = StateVariable("sys.auth.accounts"),
) {
  operator fun component1(): StateVariable = status

  operator fun component2(): AuthAccountHandle = account

  operator fun component3(): StateVariable = accounts

  fun signIn(loginHint: String = "", onSuccess: Any? = null, onError: Any? = null): AetherAction =
    Aether.auth.signIn(loginHint = loginHint, onSuccess = onSuccess, onError = onError)

  fun signOut(onSuccess: Any? = null, onError: Any? = null): AetherAction =
    Aether.auth.signOut(onSuccess = onSuccess, onError = onError)

  fun switchAccount(accountId: Any, onSuccess: Any? = null, onError: Any? = null): AetherAction =
    Aether.auth.switchAccount(accountId = accountId, onSuccess = onSuccess, onError = onError)

  fun refresh(onSuccess: Any? = null, onError: Any? = null): AetherAction =
    Aether.auth.refresh(onSuccess = onSuccess, onError = onError)
}

class NotificationsHandle(
  val permission: StateVariable = StateVariable("sys.notifications.permission"),
  val registered: StateVariable = StateVariable("sys.notifications.registered"),
) {
  operator fun component1(): StateVariable = permission

  operator fun component2(): StateVariable = registered

  fun requestPermission(onSuccess: Any? = null, onError: Any? = null): AetherAction =
    Aether.notifications.requestPermission(onSuccess = onSuccess, onError = onError)

  fun register(onSuccess: Any? = null, onError: Any? = null): AetherAction =
    Aether.notifications.register(onSuccess = onSuccess, onError = onError)

  fun unregister(onSuccess: Any? = null, onError: Any? = null): AetherAction =
    Aether.notifications.unregister(onSuccess = onSuccess, onError = onError)
}

data class FormSubmitPayload(val formAction: AetherAction, val fields: Map<String, Any>)

// =========================================================================
// REGISTRY
// =========================================================================

object AetherRegistry {
  val registeredStateVars = mutableMapOf<String, Any>()
  val registeredResources = mutableListOf<ResourceVariable>()
  var activeScreen: com.google.aetherux.protocol.UIScreen? = null
}

// =========================================================================
// UNITS (Pure Compose dp, sp, px)
// =========================================================================

open class DpValue(val value: Number) {
  override fun toString() = "${value}px"

  operator fun plus(other: DpValue): DpValue = DpValue(value.toDouble() + other.value.toDouble())

  operator fun minus(other: DpValue): DpValue = DpValue(value.toDouble() - other.value.toDouble())
}

val Int.dp: DpValue
  get() = DpValue(this)
val Double.dp: DpValue
  get() = DpValue(this)
val Float.dp: DpValue
  get() = DpValue(this)

open class SpValue(val value: Number) {
  override fun toString() = "${value}sp"

  operator fun plus(other: SpValue): SpValue = SpValue(value.toDouble() + other.value.toDouble())

  operator fun minus(other: SpValue): SpValue = SpValue(value.toDouble() - other.value.toDouble())
}

val Int.sp: SpValue
  get() = SpValue(this)
val Double.sp: SpValue
  get() = SpValue(this)
val Float.sp: SpValue
  get() = SpValue(this)

open class PxValue(val value: Number) {
  override fun toString() = "${value}px"

  operator fun plus(other: PxValue): PxValue = PxValue(value.toDouble() + other.value.toDouble())

  operator fun minus(other: PxValue): PxValue = PxValue(value.toDouble() - other.value.toDouble())
}

val Int.px: PxValue
  get() = PxValue(this)
val Double.px: PxValue
  get() = PxValue(this)
val Float.px: PxValue
  get() = PxValue(this)

// =========================================================================
// ALIGNMENT & ARRANGEMENT
// =========================================================================

open class Alignment(val value: String) {
  open fun toBoxFlexAlignments(): Pair<String, String> {
    return when (this) {
      Center -> Pair("center", "center")
      CenterHorizontally -> Pair("center", "")
      CenterVertically -> Pair("", "center")
      TopCenter -> Pair("center", "flex-start")
      BottomCenter -> Pair("center", "flex-end")
      CenterStart -> Pair("flex-start", "center")
      CenterEnd -> Pair("flex-end", "center")
      TopEnd -> Pair("flex-end", "flex-start")
      BottomStart -> Pair("flex-start", "flex-end")
      BottomEnd -> Pair("flex-end", "flex-end")
      Start -> Pair("flex-start", "")
      End -> Pair("flex-end", "")
      Top -> Pair("", "flex-start")
      Bottom -> Pair("", "flex-end")
      TopStart -> Pair("flex-start", "flex-start")
      else -> Pair(value, value)
    }
  }

  companion object {
    val TopStart = Alignment("top-start")
    val TopCenter = Alignment("top-center")
    val TopEnd = Alignment("top-end")
    val CenterStart = Alignment("center-start")
    val Center = Alignment("center")
    val CenterEnd = Alignment("center-end")
    val BottomStart = Alignment("bottom-start")
    val BottomCenter = Alignment("bottom-center")
    val BottomEnd = Alignment("bottom-end")

    val Start = Horizontal("flex-start")
    val CenterHorizontally = Horizontal("center")
    val End = Horizontal("flex-end")

    val Top = Vertical("flex-start")
    val CenterVertically = Vertical("center")
    val Bottom = Vertical("flex-end")
  }

  class Horizontal(value: String) : Alignment(value)

  class Vertical(value: String) : Alignment(value)
}

open class Arrangement(val value: String = "", val gap: DpValue? = null) {
  companion object {
    val Start = Arrangement("flex-start")
    val End = Arrangement("flex-end")
    val Top = Arrangement("flex-start")
    val Bottom = Arrangement("flex-end")
    val Center = Arrangement("center")
    val SpaceBetween = Arrangement("space-between")
    val SpaceAround = Arrangement("space-around")
    val SpaceEvenly = Arrangement("space-evenly")

    fun spacedBy(space: DpValue): Arrangement = Arrangement("", gap = space)

    fun spacedBy(space: DpValue, alignment: Alignment): Arrangement =
      Arrangement(alignment.value, gap = space)
  }
}

// =========================================================================
// LAYOUT SCOPES
// =========================================================================

interface ColumnScope {
  fun Modifier.align(alignment: Alignment.Horizontal): Modifier
}

interface RowScope {
  fun Modifier.align(alignment: Alignment.Vertical): Modifier
}

interface BoxScope {
  fun Modifier.align(alignment: Alignment): Modifier
}
