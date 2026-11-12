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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers")

package com.google.aetherux.render

import android.os.SystemClock
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider
import androidx.compose.ui.window.PopupProperties
import com.google.aetherux.adapter.DeviceHardware
import com.google.aetherux.adapter.FilePickerOptions
import com.google.aetherux.adapter.PickedFile
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

// HTML form and popover features that have no dedicated node type: `<input list>` suggestions,
// `<input size>` / `<textarea cols>` widths, `contenteditable` text, `<input type=file>`,
// `<option selected>` defaults and the popover API. Each mirrors the iOS SDK function of the
// same name (FormComponents.swift / NativeTextField.swift / NavigationComponents.swift), and the
// web, where the browser implements them natively from the attributes the SSR emits.

// --- <datalist> suggestions ----------------------------------------------------------------------

/**
 * The suggestions an `<input list>` shows for [typed]: every option containing it, ignoring case
 * (all of them for an empty field), without duplicates. Nothing is suggested once the field holds
 * exactly the only match, so a picked suggestion closes the list. Mirrors iOS
 * `datalistSuggestions(options:typed:)`.
 */
internal fun datalistSuggestions(options: List<String>, typed: String): List<String> {
  val matches =
    options
      .filter { it.isNotEmpty() && (typed.isEmpty() || it.contains(typed, ignoreCase = true)) }
      .distinct()
  if (matches.size == 1 && matches[0] == typed) return emptyList()
  return matches
}

/**
 * The option values of the `<datalist>` this input's `datalist_id` names: the list's own
 * `select_options` (value, else label), then each child `<option>`'s `text_value` (the core maps
 * `<option value>` there), else its first child's, in document order. Empty when the input has no
 * list or the id resolves to nothing. Mirrors iOS `UpbNode.datalistOptionValues(vp:)`.
 */
internal fun UpbNode.datalistOptionValues(vp: Long): List<String> {
  if (!isValid || vp == 0L) return emptyList()
  val listId = datalistId(vp)
  if (listId.isEmpty()) return emptyList()
  val list = upbFindById(vp, listId)
  if (!list.isValid) return emptyList()
  val values = LinkedHashSet<String>()
  list.forEachSelectOptions(vp) { i ->
    val v = list.selectOptionsValue(vp, i).ifEmpty { list.selectOptionsLabel(vp, i) }
    if (v.isNotEmpty()) values.add(v)
  }
  for (i in 0 until list.childCount(vp)) {
    val option = list.child(vp, i)
    val v =
      option.textValue(vp).ifEmpty {
        if (option.childCount(vp) > 0) option.child(vp, 0).textValue(vp) else ""
      }
    if (v.isNotEmpty()) values.add(v)
  }
  return values.toList()
}

/**
 * The `<datalist>` suggestion menu under a focused input: a non-focusable dropdown (the field keeps
 * focus and the keyboard while it shows) listing [suggestions]; choosing one calls [onPick].
 * Mirrors iOS `DatalistSuggestions`.
 */
@Composable
internal fun DatalistSuggestionsMenu(
  expanded: Boolean,
  suggestions: List<String>,
  colorScheme: ColorScheme,
  onDismiss: () -> Unit,
  onPick: (String) -> Unit,
) {
  DropdownMenu(
    expanded = expanded && suggestions.isNotEmpty(),
    onDismissRequest = onDismiss,
    properties = PopupProperties(focusable = false),
    containerColor = colorScheme.surface,
  ) {
    for (suggestion in suggestions) {
      DropdownMenuItem(
        text = { Text(suggestion, color = colorScheme.onSurface) },
        onClick = { onPick(suggestion) },
      )
    }
  }
}

// --- <input size> / <textarea cols> --------------------------------------------------------------

/**
 * The width of a field `columns` characters wide: `columns` times the width of "0" (CSS `ch`) plus
 * the field's own horizontal padding, or null when `columns` is not positive (no `size` / `cols`).
 * Mirrors iOS `columnFieldWidth(columns:zeroGlyphWidth:horizontalPadding:)`.
 */
internal fun columnFieldWidthDp(
  columns: Int,
  zeroGlyphWidthDp: Float,
  horizontalPaddingDp: Float,
): Float? = if (columns <= 0) null else columns * zeroGlyphWidthDp + horizontalPaddingDp

/**
 * Whether the stylesheet gives this node a width (a length, a percentage or full-width stretching),
 * which wins over `size` / `cols` as in CSS.
 */
internal fun UpbNode.hasExplicitCssWidth(
  vp: Long,
  viewportState: UiViewportState?,
  renderFlags: Long,
): Boolean =
  (renderFlags and (RENDER_FLAG_HAS_EXPLICIT_WIDTH or RENDER_FLAG_IS_FULL_WIDTH)) != 0L ||
    widthDp(vp, viewportState) != null ||
    widthFraction(vp) != null

/**
 * The width `visible_column_count` (`<input size=N>` / `<textarea cols=N>`) gives a field without a
 * CSS width: N `ch` of [textStyle], measured with the platform text measurer, plus
 * [horizontalPadding]. Null when the node has no column count or has a CSS width.
 */
@Composable
internal fun rememberColumnFieldWidth(
  node: UpbNode,
  vp: Long,
  viewportState: UiViewportState,
  renderFlags: Long,
  textStyle: TextStyle,
  horizontalPadding: Dp,
): Dp? {
  val columns = node.visibleColumnCount(vp)
  if (columns <= 0 || node.hasExplicitCssWidth(vp, viewportState, renderFlags)) return null
  val measurer = rememberTextMeasurer()
  val density = LocalDensity.current
  val zeroWidthPx = remember(textStyle, density) { measurer.measure("0", textStyle).size.width }
  val zeroWidthDp = with(density) { zeroWidthPx.toDp() }.value
  return columnFieldWidthDp(columns, zeroWidthDp, horizontalPadding.value)?.dp
}

// --- contenteditable ----------------------------------------------------------------------------

/**
 * Whether a `content_editable` value makes the element editable: "true" or "plaintext-only" (any
 * case). "false", any other value and unset are not editable. The core stores the attribute
 * verbatim, so a bare `contenteditable` (empty string) reads as unset. Mirrors iOS
 * `isContentEditableValue(_:)`.
 */
internal fun isContentEditableValue(raw: String): Boolean {
  if (raw.isEmpty()) return false
  val v = raw.trim().lowercase()
  return v == "true" || v == "plaintext-only"
}

/**
 * A `contenteditable` TEXT node: its text, editable in place in the node's own typography with no
 * field decoration. It starts from the bound `input_state_key` value, else `text_value`; each edit
 * writes the bound key (through the layout-command gate) and fires `onInput`, and losing focus
 * fires `onChange` when the text changed since focus, each with `$event.value`, as an input does.
 * Mirrors iOS `ContentEditableText`.
 */
@Composable
internal fun RenderContentEditableText(
  node: UpbNode,
  vp: Long,
  modifier: Modifier,
  viewportState: UiViewportState?,
  env: LeanRenderEnv?,
) {
  val runEnv = LocalRunActionEnv.current
  val stateStore = env?.stateStore ?: runEnv?.stateStore
  val trusted = viewportState?.isTrusted == true
  val stateKey = resolveCleanStateKey(node.inputStateKeyStr(vp))
  val nodeId = node.id(vp)
  val authored = node.textValue(vp)
  val observed =
    if (stateKey != null && stateStore != null) {
      stateStore.observeState(controlReadKey(stateKey, trusted)).value
    } else {
      null
    }
  val external = observed ?: authored
  var text by remember(nodeId) { mutableStateOf(external) }
  val lastExternal = remember(nodeId) { arrayOf(external) }
  var isFocused by remember(nodeId) { mutableStateOf(false) }
  if (lastExternal[0] != external) {
    lastExternal[0] = external
    // The user's draft wins while they type; a store change lands once they are done.
    if (!isFocused) text = external
  }
  val textAtFocus = remember(nodeId) { arrayOf<String?>(null) }
  val scope = env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
  val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
  val namespace = env?.activeNamespace ?: LocalActiveNamespace.current
  val dispatch: (String, String) -> Unit = { trigger, value ->
    val action = node.findProtoAction(vp, trigger, viewportState = viewportState)
    if (action != null && stateStore != null) {
      handleProtoAction(
        action = action,
        stateStore = stateStore,
        scope = scope,
        navigationListener = env?.navigationListener ?: runEnv?.navigationListener,
        layoutCache = env?.layoutCache ?: runEnv?.layoutCache,
        namespace = namespace,
        onStateChanged = onStateChanged,
        viewportState = viewportState,
        actionKey = "$nodeId:$trigger",
        event = InteractionEvent.of("value" to value),
      )
    }
  }
  val colorScheme = env?.colorScheme ?: Theme.colorScheme
  val color = node.textColorVal(vp, viewportState, colorScheme) ?: colorScheme.onSurface
  val style =
    androidx.compose.material3.LocalTextStyle.current.merge(
      TextStyle(
        color = color,
        fontSize = node.resolvedFontSizeSp(vp, viewportState) ?: TextUnit.Unspecified,
        fontWeight = node.resolvedFontWeight(vp),
        fontStyle = node.resolvedFontStyle(vp),
        fontFamily = node.resolvedFontFamily(vp),
        letterSpacing = node.letterSpacingSp(vp, viewportState) ?: TextUnit.Unspecified,
        lineHeight = node.lineHeightEm(vp, viewportState) ?: TextUnit.Unspecified,
        textAlign = node.textAlignVal(vp) ?: androidx.compose.ui.text.style.TextAlign.Unspecified,
      )
    )
  BasicTextField(
    value = text,
    onValueChange = { next ->
      if (next == text) return@BasicTextField
      text = next
      if (stateKey != null && stateStore != null) {
        lastExternal[0] = next
        stateStore.writeGatedState(stateKey, next, StateWriteSource.LAYOUT_COMMAND, trusted)
        onStateChanged?.invoke()
      }
      dispatch("onInput", next)
    },
    textStyle = style,
    cursorBrush = SolidColor(color),
    modifier =
      modifier.onFocusChanged { focus ->
        if (focus.isFocused && !isFocused) {
          isFocused = true
          textAtFocus[0] = text
        } else if (!focus.isFocused && isFocused) {
          isFocused = false
          val before = textAtFocus[0]
          textAtFocus[0] = null
          if (before != null && before != text) dispatch("onChange", text)
        }
      },
  )
}

// --- <input type=file> --------------------------------------------------------------------------

/**
 * The MIME types an `accept` list asks the picker for: MIME types and type wildcards ("image/" then
 * a star) as given, extensions (".pdf") through [mimeForExtension]; blanks and unknown extensions
 * are dropped, duplicates removed. Empty means any file. Mirrors iOS
 * `acceptedMediaTypesToMimeTypes(_:mimeForExtension:)`.
 */
internal fun acceptedMediaTypesToMimeTypes(
  entries: List<String>,
  mimeForExtension: (String) -> String?,
): List<String> {
  val out = LinkedHashSet<String>()
  for (raw in entries) {
    val entry = raw.trim().lowercase()
    when {
      entry.isEmpty() -> {}
      entry.startsWith(".") -> {
        val ext = entry.removePrefix(".")
        if (ext.isNotEmpty()) mimeForExtension(ext)?.takeIf { it.isNotEmpty() }?.let(out::add)
      }
      entry.contains('/') -> out.add(entry)
    }
  }
  return out.toList()
}

/** [acceptedMediaTypesToMimeTypes] of this node's `accepted_media_types`, via [MimeTypeMap]. */
internal fun UpbNode.acceptedPickerMimeTypes(vp: Long): List<String> {
  if (!isValid) return emptyList()
  val entries = ArrayList<String>()
  forEachAcceptedMediaTypes(vp) { i -> entries.add(acceptedMediaTypes(vp, i)) }
  return acceptedMediaTypesToMimeTypes(entries) { ext ->
    android.webkit.MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext)
  }
}

/**
 * What a file input stores for [files]: its value (the URIs, newline-separated) and its display
 * names (", "-separated). Mirrors iOS `fileInputSelection(_:)`.
 */
internal data class FileInputSelection(val value: String, val names: String)

internal fun fileInputSelection(files: List<PickedFile>): FileInputSelection =
  FileInputSelection(
    value = files.joinToString("\n") { it.uri },
    names = files.joinToString(", ") { it.name },
  )

/** The picker button's label, as a browser words it. Mirrors iOS `fileInputButtonLabel(_:)`. */
internal fun fileInputButtonLabel(multiple: Boolean): String =
  if (multiple) "Choose files" else "Choose file"

/** The chosen file names, or the browser's "No file chosen". Mirrors iOS. */
internal fun fileInputStatusLabel(names: String): String = names.ifEmpty { "No file chosen" }

/**
 * `<input type=file>`: a "Choose file(s)" button and the chosen names. The button opens the host
 * file picker ([DeviceHardware.showFilePicker]) restricted to `accepted_media_types` and
 * `allows_multiple_selection`. A selection writes the bound key (the URIs) and `<key>.name` (the
 * names), registers the form field and fires `onChange` with `$event.value`. Disabled when
 * `disabled` or on an untrusted route, the trust gate `device.showFilePicker` applies
 * (NativePlugins). Mirrors iOS `FileInputView`.
 */
@Composable
internal fun RenderFileInputNode(
  node: UpbNode,
  layoutModifier: Modifier,
  context: ComposeComponentContext,
) {
  val env = context.leanEnv
  val vp = env?.vp ?: LocalViewportHandle.current
  val nodeId = node.id(vp)
  val stateKey = resolveCleanStateKey(node.inputStateKeyStr(vp))
  val multiple = node.allowsMultipleSelectionVal(vp)
  val isDisabled = node.disabledVal(vp) || !context.viewportState.isTrusted
  var localNames by remember(nodeId) { mutableStateOf("") }
  val names =
    if (stateKey != null) context.observeControlState("$stateKey.name").value ?: "" else localNames
  val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
  val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
  val scope = env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
  val formName = node.formFieldNameStr(vp).ifEmpty { nodeId }
  val formId = node.owningFormId(vp)
  val colorScheme = env?.colorScheme ?: Theme.colorScheme
  val applySelection: (List<PickedFile>) -> Unit = { files ->
    val selection = fileInputSelection(files)
    if (stateKey != null) {
      context.writeControlState(stateKey, selection.value)
      context.writeControlState("$stateKey.name", selection.names)
    } else {
      localNames = selection.names
    }
    if (formName.isNotEmpty()) {
      context.viewportState.registerFormField(formId, formName, selection.value)
    }
    onStateChanged?.invoke()
    val action = node.findProtoAction(vp, "onChange", viewportState = context.viewportState)
    if (action != null) {
      handleProtoAction(
        action = action,
        stateStore = context.stateStore,
        scope = scope,
        navigationListener = context.navigationListener,
        layoutCache = context.layoutCache,
        namespace = activeNamespace,
        onStateChanged = onStateChanged,
        viewportState = context.viewportState,
        actionKey = "$nodeId:onChange",
        event = InteractionEvent.of("value" to selection.value),
      )
    }
  }
  Row(
    modifier = layoutModifier,
    horizontalArrangement = Arrangement.spacedBy(8.dp),
    verticalAlignment = Alignment.CenterVertically,
  ) {
    OutlinedButton(
      enabled = !isDisabled,
      onClick = {
        flushLiveFormDrafts(context.viewportState)
        val options =
          FilePickerOptions(mimeTypes = node.acceptedPickerMimeTypes(vp), multiple = multiple)
        DeviceHardware.showFilePicker(options) { files ->
          // The adapter may answer on any thread; a cancel (empty) or no picker (null) keeps the
          // current selection, as a browser does.
          if (!files.isNullOrEmpty()) {
            scope.launch(Dispatchers.Main) { applySelection(files) }
          }
        }
      },
    ) {
      Text(fileInputButtonLabel(multiple))
    }
    Text(text = fileInputStatusLabel(names), color = colorScheme.onSurfaceVariant)
  }
}

// --- <option selected> --------------------------------------------------------------------------

/**
 * The value a picker starts on when neither its bound key nor `text_value` holds one: the first
 * `select_options` entry marked `is_selected` (web's `<option selected>`), or, for a multiple
 * select, every marked entry joined with "," (the picker's multi-value encoding). Null when none is
 * marked. Mirrors iOS `UpbNode.initiallySelectedOptionValue(vp:multiple:)`.
 */
internal fun UpbNode.initiallySelectedOptionValue(vp: Long, multiple: Boolean): String? {
  if (!isValid) return null
  val picked = ArrayList<String>()
  forEachSelectOptions(vp) { i ->
    if ((multiple || picked.isEmpty()) && selectOptionsIsSelected(vp, i)) {
      picked.add(selectOptionsValue(vp, i).ifEmpty { selectOptionsLabel(vp, i) })
    }
  }
  return if (picked.isEmpty()) null else picked.joinToString(",")
}

// --- Popover API -------------------------------------------------------------------------------

/** `popover_mode`: how a popover opens and closes (HTML `popover`). */
internal enum class PopoverMode {
  /** Light-dismissed by a tap outside or Back. */
  AUTO,
  /** Closed only by a target action. */
  MANUAL,
  /** Like [AUTO] (tooltip-style hints). */
  HINT,
}

/**
 * The popover mode a `popover_mode` value names, or null for none. The core already maps a bare
 * `popover` to "auto"; any other non-empty value is "manual", the HTML invalid-value default.
 * Mirrors iOS `popoverMode(of:)`.
 */
internal fun popoverModeOf(raw: String): PopoverMode? {
  if (raw.isEmpty()) return null
  return when (raw.trim().lowercase()) {
    "" -> null
    "auto" -> PopoverMode.AUTO
    "hint" -> PopoverMode.HINT
    else -> PopoverMode.MANUAL
  }
}

/** The StateStore key holding whether popover [id] is open ("true" / "false"). Mirrors iOS. */
internal fun popoverOpenStateKey(id: String): String = "popover.$id.open"

/**
 * Whether a popover is open after an invoker's `popover_target_action` runs on it: "show" opens,
 * "hide" closes, anything else ("toggle", the default) flips [isOpen]. Mirrors iOS
 * `nextPopoverOpenState(action:isOpen:)`.
 */
internal fun nextPopoverOpenState(action: String, isOpen: Boolean): Boolean =
  when (action.trim().lowercase()) {
    "show" -> true
    "hide" -> false
    else -> !isOpen
  }

/**
 * How long after a light dismiss a toggle of the same popover is taken as the tap that dismissed
 * it: the invoker sits outside the popover, so tapping it to close an open popover both
 * light-dismisses and toggles. Browsers exclude the invoker from light dismiss the same way.
 */
internal const val POPOVER_LIGHT_DISMISS_GRACE_MS = 300L

/** Light-dismiss times of popovers, by id, for [POPOVER_LIGHT_DISMISS_GRACE_MS]. */
internal object PopoverLightDismiss {
  private val dismissedAt = java.util.concurrent.ConcurrentHashMap<String, Long>()

  fun markDismissed(id: String, nowMs: Long = SystemClock.uptimeMillis()) {
    dismissedAt[id] = nowMs
  }

  /** Whether a toggle of [id] at [nowMs] follows its light dismiss within the grace window. */
  fun justDismissed(id: String, nowMs: Long = SystemClock.uptimeMillis()): Boolean {
    val at = dismissedAt.remove(id) ?: return false
    return nowMs - at in 0..POPOVER_LIGHT_DISMISS_GRACE_MS
  }
}

/**
 * Runs an invoker's `popover_target_id` / `popover_target_action` (HTML `popovertarget`): shows,
 * hides or toggles the popover the id names by writing [popoverOpenStateKey]. Returns false when
 * the node targets nothing, or the target is not a popover. Mirrors iOS
 * `performPopoverTargetAction(node:vp:stateStore:)`.
 */
internal fun performPopoverTargetAction(
  node: UpbNode,
  vp: Long,
  stateStore: StateStore,
  onStateChanged: (() -> Unit)?,
): Boolean {
  if (!node.isValid || vp == 0L) return false
  val targetId = node.popoverTargetId(vp)
  if (targetId.isEmpty()) return false
  val target = upbFindById(vp, targetId)
  if (!target.isValid || popoverModeOf(target.popoverMode(vp)) == null) return false
  val key = popoverOpenStateKey(targetId)
  val isOpen = stateStore.getState(key) == "true"
  val action = node.popoverTargetAction(vp)
  val isToggle = action.isEmpty() || action.trim().lowercase() == "toggle"
  if (isToggle && !isOpen && PopoverLightDismiss.justDismissed(targetId)) return true
  val next = nextPopoverOpenState(action, isOpen)
  if (next != isOpen) {
    stateStore.setState(key, next.toString())
    onStateChanged?.invoke()
  }
  return true
}

/**
 * The handle of the popover whose content is being rendered, so the renderer's re-entry for it
 * draws the node instead of wrapping it in another popover.
 */
internal val LocalPopoverContentHandle = staticCompositionLocalOf { INVALID_NODE_HANDLE }

/** Centers the popup in the window: the UA popover style (`inset: 0; margin: auto`). */
private object CenteredInWindowPopupPositionProvider : PopupPositionProvider {
  override fun calculatePosition(
    anchorBounds: IntRect,
    windowSize: IntSize,
    layoutDirection: LayoutDirection,
    popupContentSize: IntSize,
  ): IntOffset =
    IntOffset(
      ((windowSize.width - popupContentSize.width) / 2).coerceAtLeast(0),
      ((windowSize.height - popupContentSize.height) / 2).coerceAtLeast(0),
    )
}

/**
 * A node with `popover_mode`: nothing while closed; while [popoverOpenStateKey] is "true",
 * [content] (the node itself) in a popup centered in the window, above the page. An `auto` / `hint`
 * popover is light-dismissed (a tap outside or Back closes it); a `manual` one lets taps through
 * and only closes through a target action. A popover without a background gets the UA's surface
 * fill. Mirrors iOS `PopoverContainer`.
 */
@Composable
internal fun RenderPopoverNode(
  node: UpbNode,
  vp: Long,
  mode: PopoverMode,
  renderFlags: Long,
  stateStore: StateStore,
  onStateChanged: (() -> Unit)?,
  content: @Composable () -> Unit,
) {
  val id = node.id(vp)
  val key = popoverOpenStateKey(id)
  if (stateStore.observeState(key).value != "true") return
  val lightDismiss = mode != PopoverMode.MANUAL
  val colorScheme = Theme.colorScheme
  Popup(
    popupPositionProvider = CenteredInWindowPopupPositionProvider,
    onDismissRequest = {
      if (lightDismiss) {
        PopoverLightDismiss.markDismissed(id)
        stateStore.setState(key, "false")
        onStateChanged?.invoke()
      }
    },
    properties =
      PopupProperties(
        focusable = lightDismiss,
        dismissOnBackPress = lightDismiss,
        dismissOnClickOutside = lightDismiss,
      ),
  ) {
    androidx.compose.runtime.CompositionLocalProvider(
      LocalPopoverContentHandle provides node.handle
    ) {
      if ((renderFlags and RENDER_FLAG_HAS_BACKGROUND_COLOR) == 0L) {
        Box(Modifier.background(colorScheme.surface)) { content() }
      } else {
        content()
      }
    }
  }
}
