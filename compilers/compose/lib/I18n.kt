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

// Aether i18n: catalog messages by key (`stringResource("cart.title")`, or the generated
// `Res.string.*` constants) with named ICU arguments, and locale-aware formatting. The stock
// `stringResource(R.string.x)` overloads take Android resource ids, which Aether apps do not have.

@file:Suppress("UNUSED_PARAMETER")

package com.google.aetherux

import androidx.compose.runtime.Composable
import androidx.compose.ui.text.AnnotatedString

/** The catalog message `key` in the active locale, with named ICU arguments (`"n" to count`). */
@Composable fun stringResource(key: String, vararg args: Pair<String, Any?>): String = key

/** The plural form of catalog message `key` for `count`. */
@Composable
fun pluralStringResource(key: String, count: Int, vararg args: Pair<String, Any?>): String = key

/** A catalog message with inline markup (`<b>`, `<a href>`) as styled, linked text. */
@Composable
fun annotatedStringResource(key: String, vararg args: Pair<String, Any?>): AnnotatedString =
  AnnotatedString(key)

/**
 * Formats a number for the active locale. `options` is a format spec: `"currency:USD"`,
 * `"percent"`, `"compact"`, `"decimal:2"`, ...
 */
fun formatNumber(value: Number, options: String = ""): String = value.toString()

/**
 * Formats a number with `Intl.NumberFormat`-style options: `mapOf("style" to "currency", "currency"
 * to "USD", "locale" to "en-US")`.
 */
fun formatNumber(value: Number, options: Map<String, Any?>): String = value.toString()

/** Parses a number written for the active locale (`null` when it is not one). */
fun parseNumber(value: String, options: String = ""): Double? = value.toDoubleOrNull()

/** Parses a number formatted with the same options map as [formatNumber]. */
fun parseNumber(value: String, options: Map<String, Any?>): Double? = value.toDoubleOrNull()

/**
 * Formats an epoch-millisecond timestamp for the active locale. `options` is `"short"`, `"medium"`,
 * `"long"`, `"full"`, `"date"`, `"time"`, or a skeleton such as `"yMMMd"`.
 */
fun formatDateTime(epochMillis: Long, options: String = "medium"): String = epochMillis.toString()

/** Formats a relative time (`-1, "day"` -> "yesterday") for the active locale. */
fun formatRelativeTime(value: Number, unit: String, options: String = ""): String = value.toString()

/**
 * Joins items as a locale-aware list ("a, b, and c"). `options` is `"conjunction"` or
 * `"disjunction"`.
 */
fun formatList(items: List<String>, options: String = "conjunction"): String =
  items.joinToString(", ")
