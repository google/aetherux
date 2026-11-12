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

// Expressions and operator overloading, formatters and text styles.

// =========================================================================
// EXPRESSIONS & OPERATOR OVERLOADING
// =========================================================================

abstract class AetherExpression {
  abstract fun toProtoAST(): Expr

  abstract fun serializeForLegacy(): String

  open val isDynamic: Boolean = true

  // Arithmetic Operators
  operator fun plus(other: Any): AetherExpression = BinaryOp(this, "+", toExpr(other))

  operator fun minus(other: Any): AetherExpression = BinaryOp(this, "-", toExpr(other))

  operator fun times(other: Any): AetherExpression = BinaryOp(this, "*", toExpr(other))

  operator fun div(other: Any): AetherExpression = BinaryOp(this, "/", toExpr(other))

  operator fun rem(other: Any): AetherExpression = BinaryOp(this, "%", toExpr(other))

  // Unary Operators
  operator fun not(): AetherExpression = UnaryOp("!", this)

  operator fun unaryMinus(): AetherExpression = UnaryOp("-", this)

  // Comparison & Boolean Operators
  fun eq(other: Any): AetherExpression = BinaryOp(this, "==", toExpr(other))

  fun ne(other: Any): AetherExpression = BinaryOp(this, "!=", toExpr(other))

  fun gt(other: Any): AetherExpression = BinaryOp(this, ">", toExpr(other))

  fun gte(other: Any): AetherExpression = BinaryOp(this, ">=", toExpr(other))

  fun lt(other: Any): AetherExpression = BinaryOp(this, "<", toExpr(other))

  fun lte(other: Any): AetherExpression = BinaryOp(this, "<=", toExpr(other))

  infix fun and(other: Any): AetherExpression = BinaryOp(this, "&&", toExpr(other))

  infix fun or(other: Any): AetherExpression = BinaryOp(this, "||", toExpr(other))

  infix fun orElse(other: Any): AetherExpression = BinaryOp(this, "||", toExpr(other))
}

class Literal(val value: String) : AetherExpression() {
  override fun toProtoAST(): Expr {
    val clean = stripQuotes(value)
    val constant =
      when {
        clean.equals("true", ignoreCase = true) -> Constant.newBuilder().setBoolValue(true)
        clean.equals("false", ignoreCase = true) -> Constant.newBuilder().setBoolValue(false)
        clean.toLongOrNull() != null -> Constant.newBuilder().setInt64Value(clean.toLong())
        clean.toDoubleOrNull() != null -> Constant.newBuilder().setDoubleValue(clean.toDouble())
        else -> Constant.newBuilder().setStringValue(clean)
      }
    return Expr.newBuilder().setConstExpr(constant).build()
  }

  override fun serializeForLegacy(): String = value

  override val isDynamic: Boolean = false
}

class RawIdentifier(val name: String) : AetherExpression() {
  override fun toProtoAST(): Expr {
    val ident = Expr.Ident.newBuilder().setName(name)
    return Expr.newBuilder().setIdentExpr(ident).build()
  }

  override fun serializeForLegacy(): String = name
}

class BinaryOp(val left: AetherExpression, val op: String, val right: AetherExpression) :
  AetherExpression() {
  override fun toProtoAST(): Expr {
    val cleanOp = if (op == "===") "==" else if (op == "!==") "!=" else op
    val call =
      Expr.Call.newBuilder()
        .setFunction(cleanOp)
        .addArgs(left.toProtoAST())
        .addArgs(right.toProtoAST())
    return Expr.newBuilder().setCallExpr(call).build()
  }

  override fun serializeForLegacy(): String =
    "${left.serializeForLegacy()} $op ${right.serializeForLegacy()}"
}

class UnaryOp(val op: String, val expr: AetherExpression) : AetherExpression() {
  override fun toProtoAST(): Expr {
    val fn =
      when (op) {
        "!" -> "!_"
        "-" -> "-_"
        else -> op
      }
    return Expr.newBuilder()
      .setCallExpr(Expr.Call.newBuilder().setFunction(fn).addArgs(expr.toProtoAST()))
      .build()
  }

  override fun serializeForLegacy(): String = "$op(${expr.serializeForLegacy()})"
}

class LogicalOp(val left: AetherExpression, val op: String, val right: AetherExpression) :
  AetherExpression() {
  override fun toProtoAST(): Expr {
    val call =
      Expr.Call.newBuilder().setFunction(op).addArgs(left.toProtoAST()).addArgs(right.toProtoAST())
    return Expr.newBuilder().setCallExpr(call).build()
  }

  override fun serializeForLegacy(): String =
    "(${left.serializeForLegacy()} $op ${right.serializeForLegacy()})"
}

class FunctionCall(val function: String, val args: List<AetherExpression>) : AetherExpression() {
  override fun toProtoAST(): Expr {
    val call = Expr.Call.newBuilder().setFunction(function)
    for (arg in args) {
      call.addArgs(arg.toProtoAST())
    }
    return Expr.newBuilder().setCallExpr(call).build()
  }

  override fun serializeForLegacy(): String =
    "$function(${args.joinToString(", ") { it.serializeForLegacy() }})"
}

class ComprehensionExpr(val comp: Expr.Comprehension) : AetherExpression() {
  override fun toProtoAST(): Expr = Expr.newBuilder().setComprehensionExpr(comp).build()

  override fun serializeForLegacy(): String = "comprehension"
}

object ExprNull : AetherExpression() {
  override fun toProtoAST(): Expr =
    Expr.newBuilder().setConstExpr(Constant.newBuilder().build()).build()

  override fun serializeForLegacy(): String = "null"

  override val isDynamic: Boolean = false
}

/**
 * A compile-time constant value -- in particular a list or map -- carried as a native
 * `LiteralValue` (`list_value` / `struct_value`, never JSON text). A SET_STATE of one ships it as
 * `SetStateParams.value`; inside a larger expression it lowers to a CEL list / map literal.
 */
class ConstantValue(val literal: com.google.aetherux.protocol.LiteralValue) : AetherExpression() {
  override fun toProtoAST(): Expr = literalToCel(literal)

  override fun serializeForLegacy(): String = literalToLegacyText(literal)

  override val isDynamic: Boolean = false

  private companion object {
    fun literalToCel(lit: com.google.aetherux.protocol.LiteralValue): Expr {
      val b = Expr.newBuilder()
      when {
        lit.hasListValue() -> {
          val list = Expr.CreateList.newBuilder()
          for (item in lit.listValue.itemsList) list.addElements(literalToCel(item))
          b.setListExpr(list)
        }
        lit.hasStructValue() -> {
          val struct = Expr.CreateStruct.newBuilder()
          for ((k, v) in lit.structValue.fieldsMap.toSortedMap()) {
            struct.addEntries(
              Expr.CreateStruct.Entry.newBuilder()
                .setMapKey(Expr.newBuilder().setConstExpr(Constant.newBuilder().setStringValue(k)))
                .setValue(literalToCel(v))
            )
          }
          b.setStructExpr(struct)
        }
        lit.hasStringValue() ->
          b.setConstExpr(Constant.newBuilder().setStringValue(lit.stringValue))
        lit.hasBoolValue() -> b.setConstExpr(Constant.newBuilder().setBoolValue(lit.boolValue))
        lit.hasIntValue() -> b.setConstExpr(Constant.newBuilder().setInt64Value(lit.intValue))
        lit.hasDoubleValue() ->
          b.setConstExpr(Constant.newBuilder().setDoubleValue(lit.doubleValue))
        else -> b.setConstExpr(Constant.newBuilder())
      }
      return b.build()
    }

    fun literalToLegacyText(lit: com.google.aetherux.protocol.LiteralValue): String =
      when {
        lit.hasListValue() ->
          lit.listValue.itemsList.joinToString(",", "[", "]") { literalToLegacyText(it) }
        lit.hasStructValue() ->
          lit.structValue.fieldsMap.toSortedMap().entries.joinToString(",", "{", "}") {
            "'${it.key}':${literalToLegacyText(it.value)}"
          }
        lit.hasStringValue() -> "'${lit.stringValue}'"
        lit.hasBoolValue() -> lit.boolValue.toString()
        lit.hasIntValue() -> lit.intValue.toString()
        lit.hasDoubleValue() -> lit.doubleValue.toString()
        else -> "null"
      }
  }
}

fun toExpr(value: Any?): AetherExpression =
  when (value) {
    null -> ExprNull
    is AetherExpression -> value
    is Number,
    is Boolean -> Literal(value.toString())
    is String -> Literal("'$value'")
    is Map<*, *>,
    is Iterable<*>,
    is Array<*> ->
      if (isPlainConstant(value)) {
        ConstantValue(AetherLiterals.fromValue(value))
      } else {
        Literal(value.toString())
      }
    else -> Literal(value.toString())
  }

/** True when [value] is null, a scalar, or a list / map / array of such, to any depth. */
private fun isPlainConstant(value: Any?): Boolean =
  when (value) {
    null,
    is String,
    is Char,
    is Boolean,
    is Number -> true
    is Map<*, *> -> value.all { (k, v) -> (k is String || k is Number) && isPlainConstant(v) }
    is Iterable<*> -> value.all { isPlainConstant(it) }
    is Array<*> -> value.all { isPlainConstant(it) }
    else -> false
  }

fun callFunc(name: String, vararg args: AetherExpression): FunctionCall =
  FunctionCall(name, args.toList())

fun String(value: Any?): String = value?.toString() ?: ""

fun parseFloat(value: Any?): Double = value?.toString()?.toDoubleOrNull() ?: 0.0

fun Any?.replaceRegex(pattern: String, replacement: String): String =
  this?.toString()?.replace(Regex(pattern), replacement) ?: ""

infix fun Number.orElse(fallback: Number): Double =
  if (this.toDouble() != 0.0 && !this.toDouble().isNaN()) this.toDouble() else fallback.toDouble()

fun formatNumber(value: Any, options: Any? = null): String = value.toString()

/** Parses `value` as formatted by [formatNumber] with the same `options` (`null` when it does not parse). */
fun parseNumber(value: Any?, options: Any? = null): Double? = value?.toString()?.toDoubleOrNull()

fun formatDateTime(value: Any, options: Any? = null): String = value.toString()

fun toFixed(value: Any, digits: Any = 0): String = value.toString()

class CompactDecimalFormat private constructor() {
  enum class CompactStyle {
    SHORT,
    LONG,
  }

  fun format(number: Any): String = number.toString()

  companion object {
    fun getInstance(
      locale: java.util.Locale = java.util.Locale.getDefault(),
      style: CompactStyle = CompactStyle.SHORT,
    ): CompactDecimalFormat = CompactDecimalFormat()
  }
}

/** Lowers to the host's `Intl.RelativeTimeFormat`-equivalent: `formatRelativeTime(-1, "day")`. */
fun formatRelativeTime(value: Any, unit: String, options: Any? = null): String = value.toString()

/** Lowers to the host's `Intl.ListFormat`-equivalent: `formatList(listOf("a", "b"))`. */
fun formatList(items: Any, options: Any? = null): String = items.toString()

object DateUtils {
  const val SECOND_IN_MILLIS: Long = 1_000L
  const val MINUTE_IN_MILLIS: Long = 60_000L
  const val HOUR_IN_MILLIS: Long = 3_600_000L
  const val DAY_IN_MILLIS: Long = 86_400_000L
  const val WEEK_IN_MILLIS: Long = 604_800_000L
  const val YEAR_IN_MILLIS: Long = 31_449_600_000L

  fun getRelativeTimeSpanString(time: Any): String = time.toString()

  fun getRelativeTimeSpanString(time: Any, now: Any, minResolution: Long, flags: Int = 0): String =
    time.toString()
}

/** `android.icu.text.RelativeDateTimeFormatter` surface the compiler lowers. */
class RelativeDateTimeFormatter private constructor() {
  enum class Direction {
    LAST_2,
    LAST,
    THIS,
    NEXT,
    NEXT_2,
    PLAIN,
  }

  enum class RelativeUnit {
    SECONDS,
    MINUTES,
    HOURS,
    DAYS,
    WEEKS,
    MONTHS,
    QUARTERS,
    YEARS,
  }

  enum class AbsoluteUnit {
    SUNDAY,
    MONDAY,
    TUESDAY,
    WEDNESDAY,
    THURSDAY,
    FRIDAY,
    SATURDAY,
    DAY,
    WEEK,
    MONTH,
    QUARTER,
    YEAR,
    NOW,
    HOUR,
    MINUTE,
    SECOND,
  }

  fun format(quantity: Any, direction: Direction, unit: RelativeUnit): String = quantity.toString()

  fun format(direction: Direction, unit: AbsoluteUnit): String = unit.name

  companion object {
    fun getInstance(
      locale: java.util.Locale = java.util.Locale.getDefault()
    ): RelativeDateTimeFormatter = RelativeDateTimeFormatter()
  }
}

/** `android.icu.text.ListFormatter` surface the compiler lowers. */
class ListFormatter private constructor() {
  enum class Type {
    AND,
    OR,
    UNITS,
  }

  enum class Width {
    WIDE,
    SHORT,
    NARROW,
  }

  fun format(items: Collection<*>): String = items.joinToString(", ")

  companion object {
    fun getInstance(locale: java.util.Locale = java.util.Locale.getDefault()): ListFormatter =
      ListFormatter()

    fun getInstance(locale: java.util.Locale, type: Type, width: Width): ListFormatter =
      ListFormatter()
  }
}

// -------------------------------------------------------------------------
// Rich-text messages: `Text(annotatedStringResource("legal", "b" to SpanStyle(...)))`
// -------------------------------------------------------------------------

class FontWeight private constructor(val weight: Int) {
  companion object {
    val Thin = FontWeight(100)
    val ExtraLight = FontWeight(200)
    val Light = FontWeight(300)
    val Normal = FontWeight(400)
    val Medium = FontWeight(500)
    val SemiBold = FontWeight(600)
    val Bold = FontWeight(700)
    val ExtraBold = FontWeight(800)
    val Black = FontWeight(900)
  }
}

class FontStyle private constructor(val name: String) {
  companion object {
    val Normal = FontStyle("normal")
    val Italic = FontStyle("italic")
  }
}

class FontFamily private constructor(val name: String) {
  companion object {
    val Default = FontFamily("default")
    val Monospace = FontFamily("monospace")
  }
}

/** Style template for one catalog tag (`<b>`, `<em>`, `<code>`). */
class SpanStyle(
  val fontWeight: FontWeight? = null,
  val fontStyle: FontStyle? = null,
  val fontFamily: FontFamily? = null,
  val color: Color? = null,
  val fontSize: SpValue? = null,
  val textDecoration: Any? = null,
)

/** Link template for one catalog tag (`<link>`). */
sealed class LinkAnnotation {
  class Url(val url: String) : LinkAnnotation()
}

/** Template for a self-closing `<br/>` catalog tag. */
object LineBreak

/**
 * A translated message whose catalog tags (`"Read the <link>guide</link>"`) are styled by the
 * matching `"tag" to SpanStyle(...)` / `LinkAnnotation.Url(...)` / [LineBreak] pairs. Other pairs
 * are message parameters, as in [stringResource]. Lowers to the same rich-text node as `<Trans
 * components>`; no markup is ever rendered as HTML.
 */
fun annotatedStringResource(id: Any, vararg args: Pair<String, Any?>): String = id.toString()
