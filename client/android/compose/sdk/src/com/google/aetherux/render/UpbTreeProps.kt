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

package com.google.aetherux.render

import androidx.compose.runtime.Composable

fun UpbNode.softWrapVal(vp: Long): Boolean = if (isValid) softWrap(vp) else true

fun UpbNode.checkedVal(vp: Long): Boolean? = if (isValid && hasChecked(vp)) checked(vp) else null

fun UpbNode.disabledVal(vp: Long): Boolean = isValid && disabled(vp)

fun UpbNode.readOnlyVal(vp: Long): Boolean = isValid && readOnly(vp)

fun UpbNode.autoFocusVal(vp: Long): Boolean = isValid && autoFocus(vp)

fun UpbNode.multilineVal(vp: Long): Boolean =
  isValid && (inputMultiline(vp) || semanticTag(vp) == SemanticTag.SEMANTIC_TAG_TEXTAREA_VALUE)

fun UpbNode.spellCheckVal(vp: Long): Boolean? =
  if (isValid && hasSpellCheck(vp)) spellCheck(vp) else null

fun UpbNode.maxLengthVal(vp: Long): Int? = if (isValid) maxLength(vp).takeIf { it > 0 } else null

fun UpbNode.minLengthVal(vp: Long): Int? = if (isValid) minLength(vp).takeIf { it > 0 } else null

data class TypedValidationRule(
  val ruleType: String,
  val pattern: String,
  val errorMessage: String,
  /** The compiled condition; `null` for rules that only carry a type and pattern. */
  val celCondition: ClientExpr? = null,
)

fun UpbNode.validationRulesList(
  vp: Long,
  @Suppress("UNUSED_PARAMETER") viewportState: AetherHostState? = null,
): List<TypedValidationRule> {
  if (!isValid) return emptyList()
  val count = validationRulesCount(vp)
  if (count == 0) return emptyList()
  val celConditions =
    ClientProtocolDecoder.decodeValidationRulesCelConditions(
      UpbTreeBridge.nativeNodeValidationRulesBuffer(vp, handle)
    )
  val list = ArrayList<TypedValidationRule>(count)
  for (i in 0 until count) {
    list.add(
      TypedValidationRule(
        ruleType = validationRulesRuleType(vp, i),
        pattern = validationRulesPattern(vp, i),
        errorMessage = validationRulesErrorMessage(vp, i),
        celCondition = celConditions.getOrNull(i)?.takeIf { it.rawBytes.isNotEmpty() },
      )
    )
  }
  return list
}

private fun formatValidationBound(n: Double): String =
  if (n == n.toLong().toDouble()) n.toLong().toString() else n.toString()

internal fun UpbNode.defaultValidationMessage(vp: Long, ruleType: String): String {
  val normType = ruleType.trim().lowercase()
  val title = nodeTitleStr(vp).orEmpty()
  if (
    title.isNotEmpty() && (normType == "required" || normType == "pattern" || normType == "regex")
  ) {
    return title
  }
  val ruleCount = validationRulesCount(vp)
  for (i in 0 until ruleCount) {
    val rtype = validationRulesRuleType(vp, i).trim().lowercase()
    val matches =
      rtype == normType ||
        (normType in setOf("pattern", "regex") && rtype in setOf("pattern", "regex")) ||
        (normType in setOf("cel", "custom") && rtype in setOf("cel", "custom"))
    if (matches) {
      val msg = validationRulesErrorMessage(vp, i)
      if (msg.isNotEmpty()) {
        return msg
      }
    }
  }
  return when (normType) {
    "required" -> title.ifEmpty { "This field is required" }
    "pattern",
    "regex" -> title.ifEmpty { "Invalid format" }
    "minlength" -> {
      val minLen = minLengthVal(vp) ?: 0
      "Must be at least $minLen characters"
    }
    "maxlength" -> {
      val maxLen = maxLengthVal(vp) ?: 0
      "Must be at most $maxLen characters"
    }
    "min" -> {
      val minVal = minNumberVal(vp)?.let(::formatValidationBound) ?: "0"
      "Value must be at least $minVal"
    }
    "max" -> {
      val maxVal = maxNumberVal(vp)?.let(::formatValidationBound) ?: "0"
      "Value must not exceed $maxVal"
    }
    "cel",
    "custom" -> "Validation condition failed"
    else -> "Validation failed"
  }
}

/**
 * Validates [text] as a candidate value for this input and returns the first failing rule's
 * message, or `null` when every rule passes.
 *
 * A condition is evaluated against the candidate without touching the store: the text is visible to
 * the expression as `value` and, when the input is bound, under its state key (the compiler emits
 * conditions such as `size(state.email) > 0`), so evaluation has no side effects and is safe to run
 * during composition. A condition that fails to evaluate passes, so a broken rule cannot lock a
 * field.
 */
fun UpbNode.validateInputValue(
  vp: Long,
  text: String,
  stateStore: StateStore? = null,
  viewportState: AetherHostState? = null,
): String? {
  var checkedMinLength = false
  for (rule in validationRulesList(vp, viewportState)) {
    val normalizedType = rule.ruleType.trim().lowercase()
    val condition = rule.celCondition
    if (condition != null && stateStore != null) {
      val boundKey = typedStateBindings["value"]?.stateKey?.let { resolveCleanStateKey(it) }
      val locals =
        if (boundKey.isNullOrEmpty()) mapOf("value" to text)
        else mapOf("value" to text, boundKey to text)
      val activeEngine = viewportState?.getOrCreateEngine(stateStore)
      val result =
        runCatching {
            if (activeEngine != null) {
              activeEngine.evaluateAst(condition.toByteArray(), locals)
            } else {
              val tmp = AotEngine(stateStore)
              try {
                tmp.evaluateAst(condition.toByteArray(), locals)
              } finally {
                tmp.destroy()
              }
            }
          }
          .getOrNull()
          ?.trim()
      if (result == "false" || result == "0") {
        return rule.errorMessage.ifEmpty { defaultValidationMessage(vp, normalizedType) }
      }
    }
    when (normalizedType) {
      "required" -> {
        if (text.isBlank()) {
          return rule.errorMessage.ifEmpty { defaultValidationMessage(vp, "required") }
        }
      }
      "pattern",
      "regex" -> {
        if (rule.pattern.isNotEmpty() && text.isNotEmpty()) {
          val matches = runCatching { Regex(rule.pattern).matches(text) }.getOrDefault(true)
          if (!matches) {
            return rule.errorMessage.ifEmpty { defaultValidationMessage(vp, "pattern") }
          }
        }
      }
      "minlength" -> {
        checkedMinLength = true
        val minLen = minLengthVal(vp)
        if (minLen != null && text.isNotEmpty() && text.length < minLen) {
          return rule.errorMessage.ifEmpty { defaultValidationMessage(vp, "minlength") }
        }
      }
      "maxlength" -> {
        val maxLen = maxLengthVal(vp)
        if (maxLen != null && text.length > maxLen) {
          return rule.errorMessage.ifEmpty { defaultValidationMessage(vp, "maxlength") }
        }
      }
      "min" -> {
        val minVal = minNumberVal(vp)
        val numVal = text.trim().toDoubleOrNull()
        if (minVal != null && numVal != null && numVal < minVal) {
          return rule.errorMessage.ifEmpty { defaultValidationMessage(vp, "min") }
        }
      }
      "max" -> {
        val maxVal = maxNumberVal(vp)
        val numVal = text.trim().toDoubleOrNull()
        if (maxVal != null && numVal != null && numVal > maxVal) {
          return rule.errorMessage.ifEmpty { defaultValidationMessage(vp, "max") }
        }
      }
    }
  }
  if (!checkedMinLength) {
    val minLen = minLengthVal(vp)
    if (minLen != null && text.isNotEmpty() && text.length < minLen) {
      return defaultValidationMessage(vp, "minlength")
    }
  }
  return null
}

fun UpbNode.minNumberVal(vp: Long): Double? =
  if (isValid && hasMinValueNumber(vp)) minValueNumber(vp) else null

fun UpbNode.maxNumberVal(vp: Long): Double? =
  if (isValid && hasMaxValueNumber(vp)) maxValueNumber(vp) else null

fun UpbNode.stepVal(vp: Long): Double? = if (isValid && hasValueStep(vp)) valueStep(vp) else null

fun UpbNode.progressVal(vp: Long): Float? =
  if (isValid && hasProgressValue(vp)) progressValue(vp).toFloat() else null

fun UpbNode.syncDebounceMsVal(vp: Long): Int? =
  if (isValid) inputSyncDebounceMs(vp).takeIf { it > 0 } else null

fun UpbNode.scrollItemHeightVal(vp: Long): Int? =
  if (isValid) scrollItemHeight(vp).takeIf { it > 0 } else null

fun UpbNode.scrollEndReachedThresholdVal(vp: Long): Float? =
  if (isValid) scrollEndReachedThreshold(vp).takeIf { it > 0f } else null

fun UpbNode.scrollIndicatorVisibleVal(vp: Long): Boolean = isValid && scrollIndicatorVisible(vp)

fun UpbNode.scrollVirtualizedVal(vp: Long): Boolean = isValid && scrollVirtualized(vp)

fun UpbNode.scrollVirtualizedExplicitlyOffVal(vp: Long): Boolean =
  isValid && hasScrollVirtualized(vp) && !scrollVirtualized(vp)

fun UpbNode.disableNestedScrollVal(vp: Long): Boolean =
  isValid && hasDisableNestedScroll(vp) && disableNestedScroll(vp)

fun UpbNode.scrollOverscrollModeVal(vp: Long): Int = if (isValid) scrollOverscrollMode(vp) else 0

fun UpbNode.scrollOverscanCountVal(vp: Long): Int =
  if (isValid) scrollOverscanCount(vp).coerceAtLeast(0) else 0

fun UpbNode.safeAreaScrollInsetsVal(vp: Long): Boolean =
  isValid && hasSafeAreaScrollInsets(vp) && safeAreaScrollInsets(vp)

fun UpbNode.initialScrollXVal(vp: Long): Float? =
  if (isValid && hasInitialScrollX(vp)) initialScrollX(vp) else null

fun UpbNode.initialScrollYVal(vp: Long): Float? =
  if (isValid && hasInitialScrollY(vp)) initialScrollY(vp) else null

// `dialog_modal`, `dialog_dismissible` and `drawer_modal` are optional bools with presence.
// Unset defaults to `true` on both Web and Android.
fun UpbNode.dialogModalVal(vp: Long): Boolean =
  if (!isValid) true else if (hasDialogModal(vp)) dialogModal(vp) else true

fun UpbNode.dialogDismissibleVal(vp: Long): Boolean =
  if (!isValid) true else if (hasDialogDismissible(vp)) dialogDismissible(vp) else true

fun UpbNode.drawerModalVal(vp: Long): Boolean =
  if (!isValid) true else if (hasDrawerModal(vp)) drawerModal(vp) else true

fun UpbNode.dialogBackdropBlurVal(vp: Long): Int? =
  if (isValid) dialogBackdropBlur(vp).takeIf { it > 0 } else null

fun UpbNode.dialogPresentationVal(vp: Long): Int = if (isValid) dialogPresentation(vp) else 0

fun UpbNode.dialogAutoDismissMsVal(vp: Long): Int =
  if (isValid) dialogAutoDismissMs(vp).coerceAtLeast(0) else 0

fun UpbNode.dialogScrimOpacityVal(vp: Long): Float? =
  if (isValid && hasDialogScrimOpacity(vp)) dialogScrimOpacity(vp).coerceIn(0f, 1f) else null

fun UpbNode.dialogSheetPeekFractionVal(vp: Long): Float? =
  if (isValid && hasDialogSheetPeekFraction(vp)) dialogSheetPeekFraction(vp).coerceIn(0f, 1f)
  else null

fun UpbNode.tableCellColSpanVal(vp: Long): Int =
  if (isValid) tableCellColumnSpan(vp).takeIf { it > 0 } ?: 1 else 1

fun UpbNode.a11yHeadingLevelVal(vp: Long): Int? =
  if (isValid) a11yHeadingLevel(vp).takeIf { it > 0 } else null

fun UpbNode.a11yHiddenVal(vp: Long): Boolean = isValid && a11yHidden(vp)

fun UpbNode.a11yIsContainerVal(vp: Long): Boolean =
  isValid && hasA11yIsContainer(vp) && a11yIsContainer(vp)

fun UpbNode.a11yExpandedVal(vp: Long): Boolean? =
  if (isValid && hasA11yExpanded(vp)) a11yExpanded(vp) else null

/**
 * Typed `a11y_live` (enum `A11yLiveMode`). Web emits `aria-live="polite"` / `"assertive"` and
 * nothing for NONE (html.rs L2815-2819); `null` here means "no live region".
 */
fun UpbNode.a11yLiveVal(vp: Long): androidx.compose.ui.semantics.LiveRegionMode? =
  if (!isValid) null
  else
    when (a11yLive(vp)) {
      1 -> androidx.compose.ui.semantics.LiveRegionMode.Polite
      2 -> androidx.compose.ui.semantics.LiveRegionMode.Assertive
      else -> null
    }

fun UpbNode.animationDurationMsVal(vp: Long): Int? =
  if (isValid) animationDurationMs(vp).takeIf { it > 0 } else null

fun UpbNode.animationDelayMsVal(vp: Long): Int? =
  if (isValid) animationDelayMs(vp).takeIf { it > 0 } else null

fun UpbNode.imagePriorityVal(vp: Long): Boolean = isValid && imagePriority(vp)

fun UpbNode.imageZoomableVal(vp: Long): Boolean = isValid && imageZoomable(vp)

fun UpbNode.mediaAutoPlayVal(vp: Long): Boolean = isValid && mediaAutoPlay(vp)

fun UpbNode.mediaLoopVal(vp: Long): Boolean = isValid && mediaLoop(vp)

fun UpbNode.mediaMutedVal(vp: Long): Boolean = isValid && mediaMuted(vp)

fun UpbNode.mediaControlsVisibleVal(vp: Long): Boolean? =
  if (isValid && hasMediaControlsVisible(vp)) mediaControlsVisible(vp) else null

fun UpbNode.playsInlineVal(vp: Long): Boolean? =
  if (isValid && hasPlaysInline(vp)) playsInline(vp) else null

fun UpbNode.mediaPlaybackRateVal(vp: Long): Float? =
  if (isValid && hasMediaPlaybackRate(vp)) mediaPlaybackRate(vp) else null

// --- Tier 12: attributes recovered from the untyped maps --------------------
//
// These replace `component_props` reads that could never fire. Every one of the keys is an HTML
// attribute name, so the JSX transcoder's `is_html_attribute()`
// (compilers/jsx/src/compiler.rs:150) routed the value to `html_passthrough`, and Android reads
// only `component_props` - `UpbNode.htmlPassthrough` has zero call sites. The features were
// therefore inert on Android. See the 2026-09-18 cross-platform parity audit.

/**
 * `<ol start="N">`. Absent means 1.
 *
 * Presence-driven rather than `> 0`: `<ol start="0">` and negative starts are both legal, so a
 * magnitude test would be indistinguishable from unset.
 */
fun UpbNode.listMarkerStartVal(vp: Long): Int? =
  if (isValid && hasListMarkerStart(vp)) listMarkerStart(vp) else null

/** `<ol reversed>`: count down instead of up. */
fun UpbNode.listMarkerReversedVal(vp: Long): Boolean = isValid && listMarkerReversed(vp)

/**
 * `<ol type>` / `<ul type>` marker glyph, as the generated `ListMarkerStyle` enum.
 *
 * Decoded with the standard Android idiom (`forNumber(n) ?: UNSPECIFIED`, as `inputTypeVal` does in
 * UpbTreeControls.kt), so an enum value added to the proto but not yet known to this binary
 * degrades to UNSPECIFIED rather than throwing.
 */
fun UpbNode.listMarkerStyleVal(vp: Long): ListMarkerStyle {
  if (!isValid) return ListMarkerStyle.LIST_MARKER_STYLE_UNSPECIFIED
  when (layoutStyleListStyleType(vp)) {
    1 -> return ListMarkerStyle.LIST_MARKER_STYLE_NONE
    2 -> return ListMarkerStyle.LIST_MARKER_STYLE_DISC
    3 -> return ListMarkerStyle.LIST_MARKER_STYLE_CIRCLE
    4 -> return ListMarkerStyle.LIST_MARKER_STYLE_SQUARE
    5 -> return ListMarkerStyle.LIST_MARKER_STYLE_DECIMAL
    6 -> return ListMarkerStyle.LIST_MARKER_STYLE_LOWER_ALPHA
    7 -> return ListMarkerStyle.LIST_MARKER_STYLE_UPPER_ALPHA
    8 -> return ListMarkerStyle.LIST_MARKER_STYLE_LOWER_ROMAN
    9 -> return ListMarkerStyle.LIST_MARKER_STYLE_UPPER_ROMAN
  }
  return ListMarkerStyle.forNumber(listMarkerStyle(vp))
    ?: ListMarkerStyle.LIST_MARKER_STYLE_UNSPECIFIED
}

/** `<meter low>`. Absent is distinct from 0: a `low` of 0 is a meaningful threshold. */
fun UpbNode.meterLowVal(vp: Long): Double? =
  if (isValid && hasMeterThresholdsLow(vp)) meterThresholdsLow(vp) else null

/** `<meter high>`. Absent is distinct from 0. */
fun UpbNode.meterHighVal(vp: Long): Double? =
  if (isValid && hasMeterThresholdsHigh(vp)) meterThresholdsHigh(vp) else null

/** `<meter optimum>`. Absent is distinct from 0. */
fun UpbNode.meterOptimumVal(vp: Long): Double? =
  if (isValid && hasMeterThresholdsOptimum(vp)) meterThresholdsOptimum(vp) else null

/** `<details open>`. Absent means the element controls its own expansion state. */
fun UpbNode.detailsOpenVal(vp: Long): Boolean? =
  if (isValid && hasDetailsOpen(vp)) detailsOpen(vp) else null

/**
 * HTML `hidden` or CSS `display: none`: the element is not rendered at all and occupies no space.
 *
 * This is NOT [a11yHiddenVal] (`aria-hidden`), which renders the element normally and only removes
 * it from the accessibility tree. Keep the two apart.
 */
fun UpbNode.hiddenVal(vp: Long): Boolean = isValid && hidden(vp)

/** HTML `inert`: the subtree renders, but is non-interactive and out of the a11y tree. */
fun UpbNode.inertVal(vp: Long): Boolean = isValid && inert(vp)

/** `<input name>` / `<select name>`: the field's key within its owning form. */
fun UpbNode.formFieldNameStr(vp: Long): String = if (isValid) formFieldName(vp) else ""

/** `<input form="...">`: id of the owning form. Empty means the implicit "default" form. */
fun UpbNode.formIdStr(vp: Long): String = if (isValid) formId(vp) else ""

// --- 5. Priority 1 Structured UPB Accessors (SelectOption, Repeater, AnimationTrack) ---

data class TypedSelectOption(
  val label: String,
  val value: String,
  val disabled: Boolean = false,
  val groupLabel: String = "",
) {
  val group: String
    get() = groupLabel
}

fun UpbNode.selectOptionsList(vp: Long): List<TypedSelectOption> {
  if (!isValid) return emptyList()
  val count = selectOptionsCount(vp)
  if (count == 0) return emptyList()
  val list = ArrayList<TypedSelectOption>(count)
  for (i in 0 until count) {
    val lbl = selectOptionsLabel(vp, i)
    if (lbl.isEmpty()) continue
    val rawVal = selectOptionsValue(vp, i)
    list.add(
      TypedSelectOption(
        label = lbl,
        value = rawVal.ifEmpty { lbl },
        disabled = selectOptionsDisabled(vp, i),
        groupLabel = selectOptionsGroupLabel(vp, i),
      )
    )
  }
  return list
}

// --- 6. Accessibility & Semantic Selectors ---------------------------------

@Composable
fun UpbNode.a11yLabelAttr(): String? = readTyped { n, vp -> n.a11yLabel(vp).ifEmpty { null } }

@Composable
fun UpbNode.a11yHintAttr(): String? = readTyped { n, vp -> n.a11yHint(vp).ifEmpty { null } }

@Composable
fun UpbNode.a11yRoleAttr(): String? = readTyped { n, vp -> n.a11yRole(vp).ifEmpty { null } }

@Composable
fun UpbNode.a11yHeadingLevelAttr(): Int? = readTyped { n, vp -> n.a11yHeadingLevelVal(vp) }

// --- 7. Component Prop Lookup ---
//
// `LayoutStyle.css_passthrough` is intentionally NOT exposed here. It is a web-only escape hatch;
// anything Android needs must be a strongly typed field (otherwise it is a schema/compiler gap).

fun UpbNode.componentProp(vp: Long, key: String): String? =
  if (isValid) componentProps(vp, key).ifEmpty { null } else null

fun UpbNode.componentPropOr(vp: Long, key: String, fallback: String): String =
  componentProp(vp, key) ?: fallback

fun UpbNode.hasComponentProp(vp: Long, key: String): Boolean = componentProp(vp, key) != null

@Composable
fun UpbNode.componentProp(key: String): String? = componentProp(LocalViewportHandle.current, key)

@Composable
fun UpbNode.componentPropOr(key: String, fallback: String): String =
  componentPropOr(LocalViewportHandle.current, key, fallback)

fun UpbNode.dataAttribute(vp: Long, key: String): String? =
  if (isValid) dataAttributes(vp, key).ifEmpty { null } else null

fun UpbNode.dataAttributeOr(vp: Long, key: String, fallback: String): String =
  dataAttribute(vp, key) ?: fallback

@Composable
fun UpbNode.dataAttribute(key: String): String? = dataAttribute(LocalViewportHandle.current, key)

fun UpbNode.a11yCheckedVal(vp: Long): Boolean? =
  if (isValid && hasA11yChecked(vp)) a11yChecked(vp) else null

fun UpbNode.a11ySelectedVal(vp: Long): Boolean? =
  if (isValid && hasA11ySelected(vp)) a11ySelected(vp) else null

fun UpbNode.a11yDisabledVal(vp: Long): Boolean? =
  if (isValid && hasA11yDisabled(vp)) a11yDisabled(vp) else null

fun UpbNode.a11yInvalidVal(vp: Long): Boolean? =
  if (isValid && hasA11yInvalid(vp)) a11yInvalid(vp) else null

fun UpbNode.a11yValueNowVal(vp: Long): Double? =
  if (isValid && hasA11yValueNow(vp)) a11yValueNow(vp) else null

fun UpbNode.a11yValueMinVal(vp: Long): Double? =
  if (isValid && hasA11yValueMin(vp)) a11yValueMin(vp) else null

fun UpbNode.a11yValueMaxVal(vp: Long): Double? =
  if (isValid && hasA11yValueMax(vp)) a11yValueMax(vp) else null

fun UpbNode.a11yActivationPointXVal(vp: Long): Float? =
  if (isValid && hasA11yActivationPointX(vp)) a11yActivationPointX(vp) else null

fun UpbNode.a11yActivationPointYVal(vp: Long): Float? =
  if (isValid && hasA11yActivationPointY(vp)) a11yActivationPointY(vp) else null

fun UpbNode.linkActiveColorVal(vp: Long): Int? =
  if (isValid && hasLinkActiveColor(vp)) linkActiveColor(vp) else null

fun UpbNode.highlightPaddingHorizontalVal(vp: Long): Float? =
  if (isValid && hasHighlightPaddingHorizontal(vp)) highlightPaddingHorizontal(vp) else null

fun UpbNode.highlightPaddingVerticalVal(vp: Long): Float? =
  if (isValid && hasHighlightPaddingVertical(vp)) highlightPaddingVertical(vp) else null

fun UpbNode.imageFadeTransitionVal(vp: Long): Boolean =
  isValid && hasImageFadeTransition(vp) && imageFadeTransition(vp)

fun UpbNode.imagePlaybackPlayingVal(vp: Long): Boolean? =
  if (isValid && hasImagePlaybackPlaying(vp)) imagePlaybackPlaying(vp) else null

fun UpbNode.sliderShowValueLabelVal(vp: Long): Boolean =
  isValid && hasSliderShowValueLabel(vp) && sliderShowValueLabel(vp)

fun UpbNode.sliderThumbHollowAtStartVal(vp: Long): Boolean =
  isValid && hasSliderThumbHollowAtStart(vp) && sliderThumbHollowAtStart(vp)

fun UpbNode.sliderTickVisibilityVal(vp: Long): Int =
  if (isValid && hasSliderTickVisibility(vp)) sliderTickVisibility(vp) else 0

fun UpbNode.sliderHapticFeedbackVal(vp: Long): Boolean =
  isValid && hasSliderHapticFeedback(vp) && sliderHapticFeedback(vp)

fun UpbNode.scaleToFitVal(vp: Long): Boolean = isValid && hasScaleToFit(vp) && scaleToFit(vp)

@Composable
fun UpbNode.hasComponentProp(key: String): Boolean =
  hasComponentProp(LocalViewportHandle.current, key)

// --- 8. Strongly-Typed Zero-String UPB String/Enum Accessors (NO FALLBACKS) -

fun UpbNode.customTypeStr(vp: Long): String? {
  if (!isValid || vp == 0L) return null
  if (!PerfFlags.templateArchetypes) {
    return customType(vp).ifEmpty { null }
  }
  val h = handle
  val idx = h.toInt() and TEXT_CACHE_MASK
  val cached = customTypeCache[idx]
  if (cached != null && cached.handle == h) {
    return cached.text
  }
  val raw = customType(vp)
  val resolved = if (raw.isEmpty()) null else internShortString(raw)
  customTypeCache[idx] = TextCacheEntry(h, resolved)
  return resolved
}

@Composable fun UpbNode.customTypeStr(): String? = customTypeStr(LocalViewportHandle.current)

fun UpbNode.textValueStr(vp: Long): String? {
  if (!isValid || vp == 0L) return null
  val h = handle
  val idx = h.toInt() and TEXT_CACHE_MASK
  val cached = textValueCache[idx]
  if (cached != null && cached.handle == h) {
    return cached.text
  }
  val raw = textValue(vp)
  val resolved = if (raw.isEmpty()) null else internShortString(raw)
  textValueCache[idx] = TextCacheEntry(h, resolved)
  return resolved
}

@Composable fun UpbNode.textValueStr(): String? = textValueStr(LocalViewportHandle.current)

fun UpbNode.urlStr(vp: Long): String? {
  if (!isValid || vp == 0L) return null
  if (!PerfFlags.templateArchetypes) {
    val u = url(vp)
    if (u.isNotEmpty()) return u
    val ms = mediaSrc(vp)
    if (ms.isNotEmpty()) return ms
    return null
  }
  val h = handle
  val idx = h.toInt() and TEXT_CACHE_MASK
  val cached = urlValueCache[idx]
  if (cached != null && cached.handle == h) {
    return cached.text
  }
  val u = url(vp)
  val resolved =
    if (u.isNotEmpty()) {
      internShortString(u)
    } else {
      val ms = mediaSrc(vp)
      if (ms.isNotEmpty()) internShortString(ms) else null
    }
  urlValueCache[idx] = TextCacheEntry(h, resolved)
  return resolved
}

@Composable fun UpbNode.urlStr(): String? = urlStr(LocalViewportHandle.current)

fun UpbNode.directionStr(vp: Long): String? {
  if (!isValid) return null
  val t = type(vp)
  val disp =
    if (t == 0) CssKeywords.of(CssKeywords.CSS_DISPLAY, layoutStyleDisplay(vp)).trim().lowercase()
    else ""
  if (disp == "block" || disp == "flow-root") return "vertical"
  val d = CssKeywords.of(CssKeywords.STACK_DIRECTION, layoutStyleDirection(vp))
  if (d.isNotEmpty()) return d
  if (t == 1) return "vertical"
  if (t == 0) {
    if (isBlockSemanticTag(vp)) return "vertical"
    if (disp == "flex" || disp == "inline-flex") {
      return if (layoutStyleFlexReverse(vp)) "vertical" else "horizontal"
    }
  }
  return null
}

@Composable fun UpbNode.directionStr(): String? = directionStr(LocalViewportHandle.current)

fun UpbNode.alignItemsStr(vp: Long): String? =
  if (isValid) CssKeywords.of(CssKeywords.CSS_ALIGN, layoutStyleAlignItems(vp)).ifEmpty { null }
  else null

@Composable fun UpbNode.alignItemsStr(): String? = alignItemsStr(LocalViewportHandle.current)

fun UpbNode.alignContentStr(vp: Long): String? =
  if (isValid) CssKeywords.of(CssKeywords.CSS_ALIGN, layoutStyleAlignContent(vp)).ifEmpty { null }
  else null

@Composable fun UpbNode.alignContentStr(): String? = alignContentStr(LocalViewportHandle.current)

fun UpbNode.justifyContentStr(vp: Long): String? =
  if (isValid)
    CssKeywords.of(CssKeywords.CSS_JUSTIFY_CONTENT, layoutStyleJustifyContent(vp)).ifEmpty { null }
  else null

@Composable
fun UpbNode.justifyContentStr(): String? = justifyContentStr(LocalViewportHandle.current)

fun UpbNode.alignSelfStr(vp: Long): String? {
  if (!isValid) return null
  // The legacy `UINode.align_self` string is `reserved` in layout.proto.
  return CssKeywords.of(CssKeywords.CSS_ALIGN, layoutStyleAlignSelf(vp)).ifEmpty { null }
}

@Composable fun UpbNode.alignSelfStr(): String? = alignSelfStr(LocalViewportHandle.current)

/** Box inline-axis alignment (`justify-items`); see `LayoutStyle.justify_items`. */
fun UpbNode.justifyItemsStr(vp: Long): String? =
  if (isValid) CssKeywords.of(CssKeywords.CSS_ALIGN, layoutStyleJustifyItems(vp)).ifEmpty { null }
  else null

/** Box child inline-axis alignment (`justify-self`); see `LayoutStyle.justify_self`. */
fun UpbNode.justifySelfStr(vp: Long): String? =
  if (isValid) CssKeywords.of(CssKeywords.CSS_ALIGN, layoutStyleJustifySelf(vp)).ifEmpty { null }
  else null

fun UpbNode.textAlignStr(vp: Long): String? {
  if (!isValid) return null
  // The legacy `UINode.text_align` string is `reserved` in layout.proto.
  return CssKeywords.of(CssKeywords.CSS_TEXT_ALIGN, layoutStyleTextStyleTextAlign(vp)).ifEmpty {
    null
  }
}

@Composable fun UpbNode.textAlignStr(): String? = textAlignStr(LocalViewportHandle.current)

fun UpbNode.placeholderStr(vp: Long): String? {
  if (!isValid) return null
  val ip = inputPlaceholder(vp)
  if (ip.isNotEmpty()) return ip
  val imgp = imagePlaceholder(vp)
  if (imgp.isNotEmpty()) return imgp
  return null
}

@Composable fun UpbNode.placeholderStr(): String? = placeholderStr(LocalViewportHandle.current)

fun UpbNode.inputStateKeyStr(vp: Long): String? =
  if (isValid) inputStateKey(vp).ifEmpty { null } else null

@Composable fun UpbNode.inputStateKeyStr(): String? = inputStateKeyStr(LocalViewportHandle.current)

// `SyncTriggerType` is `ALWAYS = 0` (default) and `ON_COMMIT = 1`.
fun UpbNode.inputSyncTriggerStr(vp: Long): String? {
  if (!isValid) return null
  return when (inputSyncTrigger(vp)) {
    1 -> "onCommit"
    else -> "always"
  }
}

@Composable
fun UpbNode.inputSyncTriggerStr(): String? = inputSyncTriggerStr(LocalViewportHandle.current)

fun UpbNode.scrollIsLoadingKeyStr(vp: Long): String? =
  if (isValid) scrollIsLoadingKey(vp).ifEmpty { null } else null

@Composable
fun UpbNode.scrollIsLoadingKeyStr(): String? = scrollIsLoadingKeyStr(LocalViewportHandle.current)

fun UpbNode.visibleKeyStr(vp: Long): String? {
  if (!isValid) return null
  val dk = dialogVisibleKey(vp)
  if (dk.isNotEmpty()) return dk
  val drk = drawerVisibleKey(vp)
  if (drk.isNotEmpty()) return drk
  return null
}

@Composable fun UpbNode.visibleKeyStr(): String? = visibleKeyStr(LocalViewportHandle.current)

fun UpbNode.visibleStr(vp: Long): String? =
  if (isValid) (componentProp(vp, "visible") ?: componentProp(vp, "open")) else null

fun UpbNode.drawerDirectionStr(vp: Long): String? =
  if (isValid) drawerDirection(vp).ifEmpty { null } else null

@Composable
fun UpbNode.drawerDirectionStr(): String? = drawerDirectionStr(LocalViewportHandle.current)

fun UpbNode.htmlSourceStr(vp: Long): String? =
  if (isValid) htmlSource(vp).ifEmpty { null } else null

@Composable fun UpbNode.htmlSourceStr(): String? = htmlSourceStr(LocalViewportHandle.current)

fun UpbNode.imageAltStr(vp: Long): String? = if (isValid) imageAlt(vp).ifEmpty { null } else null

@Composable fun UpbNode.imageAltStr(): String? = imageAltStr(LocalViewportHandle.current)

fun UpbNode.imageAspectScaleStr(vp: Long): String? {
  if (!isValid) return null
  val s1 = imageAspectScale(vp)
  if (s1.isNotEmpty()) return s1
  val s2 = mediaObjectFit(vp)
  if (s2.isNotEmpty()) return s2
  return null
}

@Composable
fun UpbNode.imageAspectScaleStr(): String? = imageAspectScaleStr(LocalViewportHandle.current)

fun UpbNode.imageSrcsetStr(vp: Long): String? =
  if (isValid) imageSrcset(vp).ifEmpty { null } else null

@Composable fun UpbNode.imageSrcsetStr(): String? = imageSrcsetStr(LocalViewportHandle.current)

fun UpbNode.mediaPosterStr(vp: Long): String? =
  if (isValid) mediaPoster(vp).ifEmpty { null } else null

@Composable fun UpbNode.mediaPosterStr(): String? = mediaPosterStr(LocalViewportHandle.current)

fun UpbNode.nodeTitleStr(vp: Long): String? = if (isValid) nodeTitle(vp).ifEmpty { null } else null

@Composable fun UpbNode.nodeTitleStr(): String? = nodeTitleStr(LocalViewportHandle.current)

fun UpbNode.dateTimeStr(vp: Long): String? = if (isValid) dateTime(vp).ifEmpty { null } else null

fun UpbNode.allowsMultipleSelectionVal(vp: Long): Boolean = isValid && allowsMultipleSelection(vp)

fun UpbNode.gestureDragXKeyStr(vp: Long): String? =
  if (isValid) gestureDragXKey(vp).ifEmpty { null } else null

fun UpbNode.gestureDragYKeyStr(vp: Long): String? =
  if (isValid) gestureDragYKey(vp).ifEmpty { null } else null

fun UpbNode.animationCurveStr(vp: Long): String? =
  if (isValid) animationCurve(vp).ifEmpty { null } else null

fun UpbNode.hasTrackingVe(vp: Long): Boolean = isValid && trackingId(vp).isNotEmpty()

fun UpbNode.customComponentProps(vp: Long): Map<String, String> {
  if (!isValid) return emptyMap()
  val map = HashMap<String, String>()
  urlStr(vp)?.let {
    map["url"] = it
    map["src"] = it
  }
  textValueStr(vp)?.let { map["value"] = it }
  nodeTitleStr(vp)?.let { map["title"] = it }
  dateTimeStr(vp)?.let { map["datetime"] = it }
  forEachDataAttributes(vp) { i ->
    val k = dataAttributesKey(vp, i)
    if (k.isNotEmpty() && !k.startsWith("__")) {
      dataAttribute(vp, k)?.let { map[k] = it }
    }
  }
  forEachComponentProps(vp) { i ->
    val k = componentPropsKey(vp, i)
    if (k.isNotEmpty()) {
      componentProp(vp, k)?.let { map[k] = it }
    }
  }
  return map
}

fun UpbNode.telemetryMetadata(vp: Long): Map<String, String> {
  if (!isValid) return emptyMap()
  val ve = trackingId(vp)
  val trackingType = trackingType(vp)
  val trackingDesc = trackingDescription(vp)
  val map = HashMap<String, String>(8)
  forEachComponentProps(vp) { i ->
    val k = componentPropsKey(vp, i)
    if (k.isNotEmpty() && !k.startsWith("__aether_")) {
      componentProp(vp, k)?.let { map[k] = it }
    }
  }
  if (ve.isNotEmpty()) map["ve"] = ve
  if (trackingType.isNotEmpty()) map["trackingType"] = trackingType
  if (trackingDesc.isNotEmpty()) map["trackingDescription"] = trackingDesc
  val lParent = loggedParent(vp)
  if (lParent.isValid) {
    val parentId = lParent.id(vp).ifEmpty { lParent.trackingId(vp) }
    if (parentId.isNotEmpty()) {
      map["parentElementId"] = parentId
    }
  }
  val sibIdx = loggedSiblingIndex(vp)
  if (sibIdx >= 0) {
    map["siblingIndex"] = sibIdx.toString()
  }
  return map
}
