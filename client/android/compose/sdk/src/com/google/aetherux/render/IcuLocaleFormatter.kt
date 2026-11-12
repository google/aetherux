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

import android.icu.number.Notation
import android.icu.number.NumberFormatter
import android.icu.number.Precision
import android.icu.number.Scale
import android.icu.text.CompactDecimalFormat
import android.icu.text.DecimalFormat
import android.icu.text.NumberFormat
import android.icu.util.Currency
import android.icu.util.Measure
import android.icu.util.MeasureUnit
import android.icu.util.ULocale
import android.os.Build
import android.os.LocaleList
import androidx.annotation.Keep
import java.math.BigDecimal
import java.math.MathContext
import java.math.RoundingMode
import java.util.Locale

/**
 * Structured ECMA-402 `Intl.NumberFormat` options passed from the native Rust core to
 * [AetherLocaleFormatter].
 */
@Keep
data class NumberFormatOptions(
  val style: String? = null,
  val currency: String? = null,
  val currencyDisplay: String? = null,
  val unit: String? = null,
  val unitDisplay: String? = null,
  val notation: String? = null,
  val compactDisplay: String? = null,
  val signDisplay: String? = null,
  val useGrouping: Boolean? = null,
  val minimumIntegerDigits: Int? = null,
  val minimumFractionDigits: Int? = null,
  val maximumFractionDigits: Int? = null,
  val minimumSignificantDigits: Int? = null,
  val maximumSignificantDigits: Int? = null,
  val locale: String? = null,
)

/**
 * Structured `formatDateTime` options passed from the native Rust core to [AetherLocaleFormatter].
 */
@Keep
data class DateTimeFormatOptions(
  val preset: String? = null,
  val dateStyle: String? = null,
  val timeStyle: String? = null,
  val timeZone: String? = null,
  val year: String? = null,
  val month: String? = null,
  val day: String? = null,
  val weekday: String? = null,
  val hour: String? = null,
  val minute: String? = null,
  val second: String? = null,
  val hour12: Boolean? = null,
  val locale: String? = null,
)

/**
 * Host CLDR locale formatter callback registered on [StateStore] so `formatNumber` and
 * `formatDateTime` expressions in the Rust AST evaluator and Boa sandbox delegate to the platform's
 * native ICU engine.
 */
@Keep
interface AetherLocaleFormatter {
  /** Returns the current OS/device BCP-47 locale tag (e.g. `"en-US"`, `"de-DE"`). */
  @Keep fun currentLocale(): String

  /** Formats [value] according to [options] using the resolved `options.locale`. */
  @Keep fun formatNumber(value: Double, options: NumberFormatOptions): String

  /** Formats [epochMs] according to [options] using the resolved `options.locale`. */
  @Keep fun formatDateTime(epochMs: Double, options: DateTimeFormatOptions): String

  /**
   * Formats [value] [unit]s from now like `Intl.RelativeTimeFormat` (`numeric` is `"always"` or
   * `"auto"`, `style` is `"long"`, `"short"` or `"narrow"`). An empty result makes core use its
   * `en-US` fallback.
   */
  @Keep
  fun formatRelativeTime(
    value: Double,
    unit: String,
    numeric: String,
    style: String,
    locale: String,
  ): String = ""

  /**
   * Joins [items] like `Intl.ListFormat` (`type` is `"conjunction"`, `"disjunction"` or `"unit"`).
   * An empty result makes core use its `en-US` fallback.
   */
  @Keep
  fun formatList(items: List<String>, type: String, style: String, locale: String): String = ""

  /** Direct JNI entry point invoked by `JniLocaleFormatter` in `core/src/jni_bridge.rs`. */
  @Keep
  fun formatRelativeTimeJni(
    value: Double,
    unit: String,
    numeric: String,
    style: String,
    locale: String,
  ): String = formatRelativeTime(value, unit, numeric, style, locale)

  /**
   * Direct JNI entry point invoked by `JniLocaleFormatter`; [joinedItems] is separated by U+001F.
   */
  @Keep
  fun formatListJni(joinedItems: String, type: String, style: String, locale: String): String =
    formatList(
      if (joinedItems.isEmpty()) emptyList() else joinedItems.split('\u001f'),
      type,
      style,
      locale,
    )

  /** Direct JNI entry point invoked by `JniLocaleFormatter` in `core/src/jni_bridge.rs`. */
  @Keep
  fun formatNumberJni(
    value: Double,
    style: String,
    currency: String,
    currencyDisplay: String,
    unit: String,
    unitDisplay: String,
    notation: String,
    compactDisplay: String,
    signDisplay: String,
    useGrouping: Int,
    minimumIntegerDigits: Int,
    minimumFractionDigits: Int,
    maximumFractionDigits: Int,
    minimumSignificantDigits: Int,
    maximumSignificantDigits: Int,
    locale: String,
  ): String {
    return formatNumber(
      value,
      NumberFormatOptions(
        style = style.ifEmpty { null },
        currency = currency.ifEmpty { null },
        currencyDisplay = currencyDisplay.ifEmpty { null },
        unit = unit.ifEmpty { null },
        unitDisplay = unitDisplay.ifEmpty { null },
        notation = notation.ifEmpty { null },
        compactDisplay = compactDisplay.ifEmpty { null },
        signDisplay = signDisplay.ifEmpty { null },
        useGrouping =
          when (useGrouping) {
            1 -> true
            0 -> false
            else -> null
          },
        minimumIntegerDigits = minimumIntegerDigits.takeIf { it >= 0 },
        minimumFractionDigits = minimumFractionDigits.takeIf { it >= 0 },
        maximumFractionDigits = maximumFractionDigits.takeIf { it >= 0 },
        minimumSignificantDigits = minimumSignificantDigits.takeIf { it >= 0 },
        maximumSignificantDigits = maximumSignificantDigits.takeIf { it >= 0 },
        locale = locale.ifEmpty { null },
      ),
    )
  }

  /** Direct JNI entry point invoked by `JniLocaleFormatter` in `core/src/jni_bridge.rs`. */
  @Keep
  fun formatDateTimeJni(
    epochMs: Double,
    preset: String,
    dateStyle: String,
    timeStyle: String,
    timeZone: String,
    year: String,
    month: String,
    day: String,
    weekday: String,
    hour: String,
    minute: String,
    second: String,
    hour12: Int,
    locale: String,
  ): String {
    return formatDateTime(
      epochMs,
      DateTimeFormatOptions(
        preset = preset.ifEmpty { null },
        dateStyle = dateStyle.ifEmpty { null },
        timeStyle = timeStyle.ifEmpty { null },
        timeZone = timeZone.ifEmpty { null },
        year = year.ifEmpty { null },
        month = month.ifEmpty { null },
        day = day.ifEmpty { null },
        weekday = weekday.ifEmpty { null },
        hour = hour.ifEmpty { null },
        minute = minute.ifEmpty { null },
        second = second.ifEmpty { null },
        hour12 =
          when (hour12) {
            1 -> true
            0 -> false
            else -> null
          },
        locale = locale.ifEmpty { null },
      ),
    )
  }
}

/**
 * Default Android implementation of [AetherLocaleFormatter] backed by `android.icu` CLDR data.
 *
 * Uses `android.icu.number.NumberFormatter` on API 30+ and falls back to
 * `android.icu.text.NumberFormat` / `CompactDecimalFormat` on API 24–29.
 */
@Keep
class IcuLocaleFormatter(
  private val localeProvider: () -> String = { resolveDefaultDeviceLocaleTag() }
) : AetherLocaleFormatter {

  @Keep
  override fun currentLocale(): String {
    return localeProvider().ifBlank { "en-US" }
  }

  @Keep
  override fun formatNumber(value: Double, options: NumberFormatOptions): String {
    if (value.isNaN()) return "NaN"
    if (value.isInfinite()) return if (value < 0) "-∞" else "∞"
    val cleanValue = if (value == 0.0) 0.0 else value
    val localeTag = options.locale?.trim()?.takeIf { it.isNotEmpty() } ?: currentLocale()
    val uLocale = ULocale.forLanguageTag(localeTag)

    return if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
      formatNumberApi30(cleanValue, options, uLocale)
    } else {
      formatNumberLegacy(cleanValue, options, uLocale)
    }
  }

  @Keep
  override fun formatDateTime(epochMs: Double, options: DateTimeFormatOptions): String {
    if (!epochMs.isFinite()) return ""
    val localeTag = options.locale?.trim()?.takeIf { it.isNotEmpty() } ?: currentLocale()
    val uLocale = ULocale.forLanguageTag(localeTag)
    val preset = options.preset?.trim() ?: ""

    if (preset.equals("iso", ignoreCase = true)) {
      val sdf =
        android.icu.text.SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss.SSS'Z'", ULocale.US).apply {
          timeZone = android.icu.util.TimeZone.getTimeZone("UTC")
        }
      return sdf.format(java.util.Date(epochMs.toLong()))
    }

    if (
      preset.equals("relative", ignoreCase = true) ||
        preset.equals("relative_time", ignoreCase = true) ||
        preset.equals("relativeTime", ignoreCase = true)
    ) {
      return formatRelativeDateTime(epochMs, uLocale)
    }

    var dateStyle = options.dateStyle?.trim()?.takeIf { it.isNotEmpty() }
    var timeStyle = options.timeStyle?.trim()?.takeIf { it.isNotEmpty() }
    val hasExplicitComponents =
      !options.year.isNullOrBlank() ||
        !options.month.isNullOrBlank() ||
        !options.day.isNullOrBlank() ||
        !options.weekday.isNullOrBlank() ||
        !options.hour.isNullOrBlank() ||
        !options.minute.isNullOrBlank() ||
        !options.second.isNullOrBlank()

    if (dateStyle == null && timeStyle == null && !hasExplicitComponents) {
      when (preset.lowercase(Locale.ROOT)) {
        "short",
        "short_date",
        "shortdate" -> dateStyle = "short"
        "medium",
        "date" -> dateStyle = "medium"
        "long",
        "long_date",
        "longdate" -> dateStyle = "long"
        "full" -> dateStyle = "full"
        "time",
        "short_time",
        "shorttime" -> timeStyle = "short"
        "long_time",
        "longtime" -> timeStyle = "medium"
        "datetime",
        "short_datetime",
        "shortdatetime" -> {
          dateStyle = "medium"
          timeStyle = "short"
        }
        "long_datetime",
        "longdatetime" -> {
          dateStyle = "long"
          timeStyle = "short"
        }
        else -> dateStyle = "medium"
      }
    }

    val tzId = options.timeZone?.trim()?.takeIf { it.isNotEmpty() }
    val icuTz =
      if (tzId != null) {
        android.icu.util.TimeZone.getTimeZone(tzId)
      } else {
        android.icu.util.TimeZone.getDefault()
      }

    val df: android.icu.text.DateFormat =
      if (dateStyle != null || timeStyle != null) {
        val dStyle = dateStyle?.let { mapIcuDateTimeStyle(it) }
        val tStyle = timeStyle?.let { mapIcuDateTimeStyle(it) }
        when {
          dStyle != null && tStyle != null ->
            android.icu.text.DateFormat.getDateTimeInstance(dStyle, tStyle, uLocale)
          dStyle != null -> android.icu.text.DateFormat.getDateInstance(dStyle, uLocale)
          tStyle != null -> android.icu.text.DateFormat.getTimeInstance(tStyle, uLocale)
          else ->
            android.icu.text.DateFormat.getDateInstance(android.icu.text.DateFormat.MEDIUM, uLocale)
        }
      } else {
        val skeleton = buildIcuSkeleton(options)
        android.icu.text.DateFormat.getInstanceForSkeleton(skeleton.ifEmpty { "yMMMd" }, uLocale)
      }

    df.timeZone = icuTz
    return df.format(java.util.Date(epochMs.toLong()))
  }

  @Keep
  override fun formatRelativeTime(
    value: Double,
    unit: String,
    numeric: String,
    style: String,
    locale: String,
  ): String {
    // RelativeDateTimeUnit + format(double, unit) need API 28; older devices use core's fallback.
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.P || !value.isFinite()) return ""
    val rdtUnit =
      when (unit) {
        "year" -> android.icu.text.RelativeDateTimeFormatter.RelativeDateTimeUnit.YEAR
        "quarter" -> android.icu.text.RelativeDateTimeFormatter.RelativeDateTimeUnit.QUARTER
        "month" -> android.icu.text.RelativeDateTimeFormatter.RelativeDateTimeUnit.MONTH
        "week" -> android.icu.text.RelativeDateTimeFormatter.RelativeDateTimeUnit.WEEK
        "day" -> android.icu.text.RelativeDateTimeFormatter.RelativeDateTimeUnit.DAY
        "hour" -> android.icu.text.RelativeDateTimeFormatter.RelativeDateTimeUnit.HOUR
        "minute" -> android.icu.text.RelativeDateTimeFormatter.RelativeDateTimeUnit.MINUTE
        "second" -> android.icu.text.RelativeDateTimeFormatter.RelativeDateTimeUnit.SECOND
        else -> return ""
      }
    val icuStyle =
      when (style) {
        "short" -> android.icu.text.RelativeDateTimeFormatter.Style.SHORT
        "narrow" -> android.icu.text.RelativeDateTimeFormatter.Style.NARROW
        else -> android.icu.text.RelativeDateTimeFormatter.Style.LONG
      }
    return try {
      val uLocale = ULocale.forLanguageTag(locale.ifBlank { currentLocale() })
      val rdtf =
        android.icu.text.RelativeDateTimeFormatter.getInstance(
          uLocale,
          null,
          icuStyle,
          android.icu.text.DisplayContext.CAPITALIZATION_NONE,
        )
      if (numeric == "auto") rdtf.format(value, rdtUnit) else rdtf.formatNumeric(value, rdtUnit)
    } catch (_: Exception) {
      ""
    }
  }

  @Keep
  override fun formatList(
    items: List<String>,
    type: String,
    style: String,
    locale: String,
  ): String {
    if (items.isEmpty()) return ""
    // ListFormatter is API 26; type/width variants are API 33. Otherwise use core's fallback.
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return ""
    return try {
      val uLocale = ULocale.forLanguageTag(locale.ifBlank { currentLocale() })
      val plainConjunction =
        (type.isEmpty() || type == "conjunction") && (style.isEmpty() || style == "long")
      val formatter =
        if (Build.VERSION.SDK_INT >= 33) {
          val icuType =
            when (type) {
              "disjunction" -> android.icu.text.ListFormatter.Type.OR
              "unit" -> android.icu.text.ListFormatter.Type.UNITS
              else -> android.icu.text.ListFormatter.Type.AND
            }
          val icuWidth =
            when (style) {
              "short" -> android.icu.text.ListFormatter.Width.SHORT
              "narrow" -> android.icu.text.ListFormatter.Width.NARROW
              else -> android.icu.text.ListFormatter.Width.WIDE
            }
          android.icu.text.ListFormatter.getInstance(uLocale, icuType, icuWidth)
        } else if (plainConjunction) {
          android.icu.text.ListFormatter.getInstance(uLocale)
        } else {
          return ""
        }
      formatter.format(items)
    } catch (_: Exception) {
      ""
    }
  }

  private fun formatRelativeDateTime(epochMs: Double, uLocale: ULocale): String {
    return try {
      val rdtf = android.icu.text.RelativeDateTimeFormatter.getInstance(uLocale)
      val diffSec = ((epochMs - System.currentTimeMillis()) / 1000.0).toLong()
      val absSec = kotlin.math.abs(diffSec)
      if (absSec < 45L) {
        return rdtf.format(
          android.icu.text.RelativeDateTimeFormatter.Direction.PLAIN,
          android.icu.text.RelativeDateTimeFormatter.AbsoluteUnit.NOW,
        ) ?: "just now"
      }
      val direction =
        if (diffSec < 0) {
          android.icu.text.RelativeDateTimeFormatter.Direction.LAST
        } else {
          android.icu.text.RelativeDateTimeFormatter.Direction.NEXT
        }
      when {
        absSec < 3600L -> {
          val mins = kotlin.math.max(1L, kotlin.math.round(absSec / 60.0).toLong())
          rdtf.format(
            mins.toDouble(),
            direction,
            android.icu.text.RelativeDateTimeFormatter.RelativeUnit.MINUTES,
          )
        }
        absSec < 86400L -> {
          val hours = kotlin.math.max(1L, kotlin.math.round(absSec / 3600.0).toLong())
          rdtf.format(
            hours.toDouble(),
            direction,
            android.icu.text.RelativeDateTimeFormatter.RelativeUnit.HOURS,
          )
        }
        absSec < 2592000L -> {
          val days = kotlin.math.max(1L, kotlin.math.round(absSec / 86400.0).toLong())
          rdtf.format(
            days.toDouble(),
            direction,
            android.icu.text.RelativeDateTimeFormatter.RelativeUnit.DAYS,
          )
        }
        absSec < 31536000L -> {
          val months = kotlin.math.round(absSec / 2592000.0).toLong().coerceIn(1L, 11L)
          rdtf.format(
            months.toDouble(),
            direction,
            android.icu.text.RelativeDateTimeFormatter.RelativeUnit.MONTHS,
          )
        }
        else -> {
          val years = kotlin.math.max(1L, kotlin.math.round(absSec / 31536000.0).toLong())
          rdtf.format(
            years.toDouble(),
            direction,
            android.icu.text.RelativeDateTimeFormatter.RelativeUnit.YEARS,
          )
        }
      } ?: ""
    } catch (_: Exception) {
      ""
    }
  }

  private fun mapIcuDateTimeStyle(style: String): Int {
    return when (style.lowercase(Locale.ROOT)) {
      "full" -> android.icu.text.DateFormat.FULL
      "long" -> android.icu.text.DateFormat.LONG
      "short" -> android.icu.text.DateFormat.SHORT
      else -> android.icu.text.DateFormat.MEDIUM
    }
  }

  private fun buildIcuSkeleton(options: DateTimeFormatOptions): String {
    val sb = StringBuilder()
    when (options.weekday?.lowercase(Locale.ROOT)) {
      "long" -> sb.append("EEEE")
      "narrow" -> sb.append("EEEEE")
      "short" -> sb.append("EEE")
    }
    when (options.year?.lowercase(Locale.ROOT)) {
      "2-digit" -> sb.append("yy")
      "numeric" -> sb.append("y")
    }
    when (options.month?.lowercase(Locale.ROOT)) {
      "2-digit" -> sb.append("MM")
      "numeric" -> sb.append("M")
      "narrow" -> sb.append("MMMMM")
      "short" -> sb.append("MMM")
      "long" -> sb.append("MMMM")
    }
    when (options.day?.lowercase(Locale.ROOT)) {
      "2-digit" -> sb.append("dd")
      "numeric" -> sb.append("d")
    }
    val hourOpt = options.hour?.lowercase(Locale.ROOT)
    if (hourOpt == "2-digit" || hourOpt == "numeric") {
      val twoDigit = hourOpt == "2-digit"
      when (options.hour12) {
        true -> sb.append(if (twoDigit) "hh" else "h")
        false -> sb.append(if (twoDigit) "HH" else "H")
        null -> sb.append(if (twoDigit) "jj" else "j")
      }
    }
    when (options.minute?.lowercase(Locale.ROOT)) {
      "2-digit" -> sb.append("mm")
      "numeric" -> sb.append("m")
    }
    when (options.second?.lowercase(Locale.ROOT)) {
      "2-digit" -> sb.append("ss")
      "numeric" -> sb.append("s")
    }
    return sb.toString()
  }

  @androidx.annotation.RequiresApi(Build.VERSION_CODES.R)
  private fun formatNumberApi30(
    cleanValue: Double,
    options: NumberFormatOptions,
    uLocale: ULocale,
  ): String {
    val style = options.style?.lowercase(Locale.ROOT) ?: "decimal"
    val notation = options.notation?.lowercase(Locale.ROOT) ?: "standard"
    val currencyCode = options.currency?.uppercase(Locale.ROOT) ?: "USD"
    val currencyObj =
      if (style == "currency") {
        try {
          Currency.getInstance(currencyCode)
        } catch (_: Exception) {
          Currency.getInstance("USD")
        }
      } else {
        null
      }

    var settings = NumberFormatter.withLocale(uLocale).roundingMode(RoundingMode.HALF_UP)

    when (notation) {
      "compact" -> {
        val compactDisplay = options.compactDisplay?.lowercase(Locale.ROOT) ?: "short"
        settings =
          settings.notation(
            if (compactDisplay == "long") Notation.compactLong() else Notation.compactShort()
          )
      }
      "scientific" -> settings = settings.notation(Notation.scientific())
      "engineering" -> settings = settings.notation(Notation.engineering())
      else -> settings = settings.notation(Notation.simple())
    }

    var unitWidth: NumberFormatter.UnitWidth? = null
    when (style) {
      "currency" -> {
        if (currencyObj != null) {
          settings = settings.unit(currencyObj)
        }
        unitWidth =
          when (options.currencyDisplay?.lowercase(Locale.ROOT)) {
            "code" -> NumberFormatter.UnitWidth.ISO_CODE
            "name" -> NumberFormatter.UnitWidth.FULL_NAME
            "narrowsymbol" -> NumberFormatter.UnitWidth.NARROW
            else -> NumberFormatter.UnitWidth.SHORT
          }
      }
      "percent" -> {
        settings = settings.unit(MeasureUnit.PERCENT).scale(Scale.powerOfTen(2))
      }
      "unit" -> {
        val measureUnit = resolveMeasureUnit(options.unit)
        if (measureUnit != null) {
          settings = settings.unit(measureUnit)
          unitWidth =
            when (options.unitDisplay?.lowercase(Locale.ROOT)) {
              "long" -> NumberFormatter.UnitWidth.FULL_NAME
              "narrow" -> NumberFormatter.UnitWidth.NARROW
              else -> NumberFormatter.UnitWidth.SHORT
            }
        }
      }
    }
    if (unitWidth != null) {
      settings = settings.unitWidth(unitWidth)
    }

    val minSig = options.minimumSignificantDigits
    val maxSig = options.maximumSignificantDigits
    if (minSig != null || maxSig != null) {
      val lo = (minSig ?: 1).coerceIn(1, 21)
      val hi = (maxSig ?: 21).coerceIn(lo, 21)
      settings = settings.precision(Precision.minMaxSignificantDigits(lo, hi))
    } else if (
      notation != "compact" ||
        options.minimumFractionDigits != null ||
        options.maximumFractionDigits != null
    ) {
      val defaultFrac =
        when (style) {
          "currency" -> (currencyObj?.defaultFractionDigits ?: 2).coerceAtLeast(0)
          "percent" -> 0
          else -> 0
        }
      val defaultMaxFrac =
        when (style) {
          "currency" -> (currencyObj?.defaultFractionDigits ?: 2).coerceAtLeast(0)
          "percent" -> 0
          else -> 3
        }
      val minFrac = (options.minimumFractionDigits ?: defaultFrac).coerceIn(0, 20)
      val maxFrac =
        (options.maximumFractionDigits ?: defaultMaxFrac.coerceAtLeast(minFrac)).coerceIn(
          minFrac,
          20,
        )
      settings = settings.precision(Precision.minMaxFraction(minFrac, maxFrac))
    }

    val minInt = options.minimumIntegerDigits
    if (minInt != null && minInt > 1) {
      settings =
        settings.integerWidth(android.icu.number.IntegerWidth.zeroFillTo(minInt.coerceIn(1, 21)))
    }

    if (options.useGrouping == false) {
      settings = settings.grouping(NumberFormatter.GroupingStrategy.OFF)
    }

    when (options.signDisplay?.lowercase(Locale.ROOT)) {
      "always" -> settings = settings.sign(NumberFormatter.SignDisplay.ALWAYS)
      "never" -> settings = settings.sign(NumberFormatter.SignDisplay.NEVER)
      "exceptzero" -> settings = settings.sign(NumberFormatter.SignDisplay.EXCEPT_ZERO)
      else -> {}
    }

    val bd = BigDecimal.valueOf(cleanValue)
    return settings.format(bd).toString()
  }

  private fun formatNumberLegacy(
    cleanValue: Double,
    options: NumberFormatOptions,
    uLocale: ULocale,
  ): String {
    val style = options.style?.lowercase(Locale.ROOT) ?: "decimal"
    val notation = options.notation?.lowercase(Locale.ROOT) ?: "standard"

    if (notation == "compact") {
      val compactStyle =
        if (options.compactDisplay?.lowercase(Locale.ROOT) == "long") {
          CompactDecimalFormat.CompactStyle.LONG
        } else {
          CompactDecimalFormat.CompactStyle.SHORT
        }
      val cdf = CompactDecimalFormat.getInstance(uLocale, compactStyle)
      cdf.roundingMode = android.icu.math.BigDecimal.ROUND_HALF_UP
      options.maximumFractionDigits?.let { cdf.maximumFractionDigits = it.coerceIn(0, 20) }
      options.minimumFractionDigits?.let { cdf.minimumFractionDigits = it.coerceIn(0, 20) }
      return cdf.format(BigDecimal.valueOf(cleanValue))
    }

    val currencyCode = options.currency?.uppercase(Locale.ROOT) ?: "USD"
    val currencyObj =
      if (style == "currency") {
        try {
          Currency.getInstance(currencyCode)
        } catch (_: Exception) {
          Currency.getInstance("USD")
        }
      } else {
        null
      }

    if (style == "unit") {
      val measureUnit = resolveMeasureUnit(options.unit)
      if (measureUnit != null) {
        val width =
          when (options.unitDisplay?.lowercase(Locale.ROOT)) {
            "long" -> android.icu.text.MeasureFormat.FormatWidth.WIDE
            "narrow" -> android.icu.text.MeasureFormat.FormatWidth.NARROW
            else -> android.icu.text.MeasureFormat.FormatWidth.SHORT
          }
        val mf = android.icu.text.MeasureFormat.getInstance(uLocale, width)
        return mf.format(Measure(BigDecimal.valueOf(cleanValue), measureUnit))
      }
    }

    val nf: NumberFormat =
      when (style) {
        "currency" -> {
          val mode =
            if (options.currencyDisplay?.lowercase(Locale.ROOT) == "code") {
              NumberFormat.ISOCURRENCYSTYLE
            } else if (options.currencyDisplay?.lowercase(Locale.ROOT) == "name") {
              NumberFormat.PLURALCURRENCYSTYLE
            } else {
              NumberFormat.CURRENCYSTYLE
            }
          NumberFormat.getInstance(uLocale, mode).apply {
            if (currencyObj != null) {
              currency = currencyObj
            }
          }
        }
        "percent" -> NumberFormat.getPercentInstance(uLocale)
        else ->
          if (notation == "scientific" || notation == "engineering") {
            NumberFormat.getScientificInstance(uLocale)
          } else {
            NumberFormat.getNumberInstance(uLocale)
          }
      }

    nf.roundingMode = android.icu.math.BigDecimal.ROUND_HALF_UP
    if (options.useGrouping != null) {
      nf.isGroupingUsed = options.useGrouping
    }
    options.minimumIntegerDigits?.let { nf.minimumIntegerDigits = it.coerceIn(1, 21) }

    val minSig = options.minimumSignificantDigits
    val maxSig = options.maximumSignificantDigits
    if ((minSig != null || maxSig != null) && nf is DecimalFormat) {
      val lo = (minSig ?: 1).coerceIn(1, 21)
      val hi = (maxSig ?: 21).coerceIn(lo, 21)
      nf.setSignificantDigitsUsed(true)
      nf.minimumSignificantDigits = lo
      nf.maximumSignificantDigits = hi
      return nf.format(BigDecimal.valueOf(cleanValue))
    }

    val defaultMinFrac =
      when (style) {
        "currency" -> (currencyObj?.defaultFractionDigits ?: 2).coerceAtLeast(0)
        "percent" -> 0
        else -> 0
      }
    val defaultMaxFrac =
      when (style) {
        "currency" -> (currencyObj?.defaultFractionDigits ?: 2).coerceAtLeast(0)
        "percent" -> 0
        else -> 3
      }
    val minFrac = (options.minimumFractionDigits ?: defaultMinFrac).coerceIn(0, 20)
    val maxFrac =
      (options.maximumFractionDigits ?: defaultMaxFrac.coerceAtLeast(minFrac)).coerceIn(minFrac, 20)
    nf.minimumFractionDigits = minFrac
    nf.maximumFractionDigits = maxFrac

    var bd = BigDecimal.valueOf(cleanValue)
    if (options.signDisplay?.lowercase(Locale.ROOT) == "never") {
      bd = bd.abs(MathContext.UNLIMITED)
    }
    val formatted = nf.format(bd)
    return when (options.signDisplay?.lowercase(Locale.ROOT)) {
      "always" -> if (cleanValue >= 0.0 && !formatted.startsWith("+")) "+$formatted" else formatted
      "exceptzero" ->
        if (cleanValue > 0.0 && !formatted.startsWith("+")) "+$formatted" else formatted
      else -> formatted
    }
  }

  companion object {
    internal fun resolveDefaultDeviceLocaleTag(): String {
      return try {
        val sysLocales = android.content.res.Resources.getSystem().configuration.locales
        val primary =
          (if (!sysLocales.isEmpty) sysLocales.get(0) else null)
            ?: LocaleList.getDefault().let { if (!it.isEmpty) it.get(0) else null }
            ?: Locale.getDefault()
        primary.toLanguageTag().ifBlank { "en-US" }
      } catch (_: Exception) {
        Locale.getDefault().toLanguageTag().ifBlank { "en-US" }
      }
    }

    private fun resolveMeasureUnit(unitName: String?): MeasureUnit? {
      return when (unitName?.lowercase(Locale.ROOT)) {
        "percent" -> if (Build.VERSION.SDK_INT >= 30) MeasureUnit.PERCENT else null
        "celsius" -> MeasureUnit.CELSIUS
        "fahrenheit" -> MeasureUnit.FAHRENHEIT
        "kilometer" -> MeasureUnit.KILOMETER
        "meter" -> MeasureUnit.METER
        "centimeter" -> MeasureUnit.CENTIMETER
        "millimeter" -> MeasureUnit.MILLIMETER
        "mile" -> MeasureUnit.MILE
        "yard" -> MeasureUnit.YARD
        "foot" -> MeasureUnit.FOOT
        "inch" -> MeasureUnit.INCH
        "kilogram" -> MeasureUnit.KILOGRAM
        "gram" -> MeasureUnit.GRAM
        "pound" -> MeasureUnit.POUND
        "ounce" -> MeasureUnit.OUNCE
        "liter" -> MeasureUnit.LITER
        "milliliter" -> MeasureUnit.MILLILITER
        "gallon" -> MeasureUnit.GALLON
        "second" -> MeasureUnit.SECOND
        "millisecond" -> MeasureUnit.MILLISECOND
        "minute" -> MeasureUnit.MINUTE
        "hour" -> MeasureUnit.HOUR
        "day" -> MeasureUnit.DAY
        "week" -> MeasureUnit.WEEK
        "month" -> MeasureUnit.MONTH
        "year" -> MeasureUnit.YEAR
        "byte" -> MeasureUnit.BYTE
        "kilobyte" -> MeasureUnit.KILOBYTE
        "megabyte" -> MeasureUnit.MEGABYTE
        "gigabyte" -> MeasureUnit.GIGABYTE
        "terabyte" -> MeasureUnit.TERABYTE
        "bit" -> MeasureUnit.BIT
        "kilometer-per-hour" -> MeasureUnit.KILOMETER_PER_HOUR
        "mile-per-hour" -> MeasureUnit.MILE_PER_HOUR
        "meter-per-second" -> MeasureUnit.METER_PER_SECOND
        else -> null
      }
    }
  }
}
