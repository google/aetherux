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

@file:Suppress("PackageName", "GlobalCoroutineDispatchers", "DiscouragedApi")
@file:OptIn(
  androidx.compose.foundation.layout.ExperimentalLayoutApi::class,
  androidx.compose.foundation.ExperimentalFoundationApi::class,
  androidx.compose.material3.ExperimentalMaterial3Api::class,
)

package com.google.aetherux.render

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.collectIsPressedAsState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.defaultMinSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CheckboxDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.RadioButton
import androidx.compose.material3.RadioButtonDefaults
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.NonRestartableComposable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.SemanticsPropertyKey
import androidx.compose.ui.semantics.SemanticsPropertyReceiver
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.google.aetherux.adapter.NavigationListener
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

internal fun ComponentRegistry.registerFormComponents() {
  register("INPUT") { node, layoutModifier, context ->
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    val nodeId = node.id(vp)
    val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
    val coroutineScope =
      env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
    val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current

    // `input_type` wins over the legacy `input_type_number` bool (html.rs:3787-3798). Web
    // renders DATE / DATE_TIME as native `<input type=date|datetime-local>`; the closest
    // Android equivalent is the DATE_PICKER widget, which reads the same typed fields
    // (`text_value`, `input_state_key`, `min_value`/`max_value`).
    val inputKind = node.effectiveInputTypeVal(vp)
    if (inputKind == InputType.INPUT_TYPE_DATE || inputKind == InputType.INPUT_TYPE_DATE_TIME) {
      val datePicker = get("DatePicker")
      if (datePicker != null) {
        datePicker(node, layoutModifier, context)
        return@register
      }
    }
    // `<input type=file>` is a picker button, not a text field (FormExtras.kt; iOS `.file`).
    if (inputKind == InputType.INPUT_TYPE_FILE) {
      RenderFileInputNode(node, layoutModifier, context)
      return@register
    }

    val attrStateKey = node.inputStateKeyStr(vp)
    val rawStateKey =
      attrStateKey
        ?: if ((node.renderFlags(vp) and RENDER_FLAG_HAS_REACTIVE_BINDINGS) != 0L) {
          node.typedStateBindings["value"]?.takeIf { it.hasIdentExpr() }?.identExpr?.name
        } else {
          null
        }
    val stateKey = resolveCleanStateKey(rawStateKey)
    val readStateKey = stateKey ?: node.formFieldNameStr(vp).takeIf { it.isNotEmpty() }
    val defaultValue = node.textValueStr(vp) ?: ""

    val initialVal =
      if (readStateKey != null) {
        context.stateStore
          .observeState(controlReadKey(readStateKey, context.viewportState.isTrusted))
          .value ?: defaultValue
      } else {
        defaultValue
      }

    val resolvedFormName = node.formFieldNameStr(vp).ifEmpty { nodeId }
    val resolvedFormId = node.owningFormId(vp)

    val shouldSelectAll =
      (context.stateStore.observeState("sys.focused_node_id").value == nodeId ||
        context.stateStore.observeState("sys.focus_target_id").value == nodeId) &&
        context.stateStore.observeState("sys.focus.select_all").value == "true"
    var textFieldValue by
      remember(nodeId) {
        if (resolvedFormName.isNotEmpty()) {
          context.viewportState.registerFormField(resolvedFormId, resolvedFormName, initialVal)
        }
        mutableStateOf(
          androidx.compose.ui.text.input.TextFieldValue(
            text = initialVal,
            selection =
              if (shouldSelectAll) {
                androidx.compose.ui.text.TextRange(0, initialVal.length)
              } else {
                androidx.compose.ui.text.TextRange(initialVal.length)
              },
          )
        )
      }
    val lastExternalInputState =
      remember(nodeId) {
        arrayOf<Any?>(initialVal, shouldSelectAll, resolvedFormId, resolvedFormName)
      }
    if (
      lastExternalInputState[0] != initialVal ||
        (shouldSelectAll && lastExternalInputState[1] != true)
    ) {
      lastExternalInputState[0] = initialVal
      lastExternalInputState[1] = shouldSelectAll
      if (initialVal != textFieldValue.text || shouldSelectAll) {
        val targetSelection =
          if (shouldSelectAll) {
            androidx.compose.ui.text.TextRange(0, initialVal.length)
          } else {
            androidx.compose.ui.text.TextRange(
              textFieldValue.selection.start.coerceAtMost(initialVal.length),
              textFieldValue.selection.end.coerceAtMost(initialVal.length),
            )
          }
        textFieldValue =
          androidx.compose.ui.text.input.TextFieldValue(
            text = initialVal,
            selection = targetSelection,
          )
      }
      if (resolvedFormName.isNotEmpty()) {
        context.viewportState.registerFormField(resolvedFormId, resolvedFormName, initialVal)
      }
    } else {
      lastExternalInputState[1] = shouldSelectAll
    }
    // The field moved to another form / was renamed without a value change: re-register it
    // under the new name, as the LaunchedEffect keyed on both used to.
    if (
      lastExternalInputState[2] != resolvedFormId || lastExternalInputState[3] != resolvedFormName
    ) {
      lastExternalInputState[2] = resolvedFormId
      lastExternalInputState[3] = resolvedFormName
      if (resolvedFormName.isNotEmpty()) {
        context.viewportState.registerFormField(resolvedFormId, resolvedFormName, initialVal)
      }
    }
    val localText = textFieldValue.text
    val focusManager = LocalFocusManager.current
    var hasGainedFocus by remember(nodeId) { mutableStateOf(false) }

    // `input_sync_trigger` is typed: ALWAYS (the default) syncs on every keystroke (debounced when
    // `sync_debounce_ms` > 0); ON_COMMIT only syncs on blur / IME done / action.
    val syncAlways = node.inputSyncTriggerStr(vp) == "always"
    val renderFlags = node.renderFlags(vp)
    val debounceMs = node.syncDebounceMsVal(vp)?.toLong() ?: 0L
    var debounceJob by remember(nodeId) { mutableStateOf<Job?>(null) }
    val isMultiline = node.multilineVal(vp)

    // Typed form-control attributes (html.rs:3701-3805 emits the same set as HTML attrs).
    val isReadOnly = node.readOnlyVal(vp)
    val isDisabled = node.disabledVal(vp)
    val pointerEventsNone = node.isPointerEventsNone(vp)
    val maxLength = node.maxLengthVal(vp)
    val minLength = node.minLengthVal(vp)
    val spellCheck = node.spellCheckVal(vp)
    val capitalization = node.textCapitalizationVal(vp)
    val visibleLines = node.visibleLineCountVal(vp)
    val autofillType = autofillContentTypeForHint(node.autofillHintStr(vp))
    val isPassword = inputKind == InputType.INPUT_TYPE_PASSWORD
    val inputMode = node.inputModeVal(vp)
    val enterKeyHint = node.enterKeyHintVal(vp)
    val resolvedKeyboardType =
      when (inputMode) {
        InputMode.INPUT_MODE_DECIMAL -> KeyboardType.Decimal
        InputMode.INPUT_MODE_NUMERIC -> KeyboardType.Number
        InputMode.INPUT_MODE_TEL -> KeyboardType.Phone
        InputMode.INPUT_MODE_EMAIL -> KeyboardType.Email
        InputMode.INPUT_MODE_URL -> KeyboardType.Uri
        InputMode.INPUT_MODE_NONE,
        InputMode.INPUT_MODE_TEXT,
        InputMode.INPUT_MODE_SEARCH -> KeyboardType.Text
        else -> keyboardTypeForInput(inputKind)
      }
    val resolvedImeAction =
      when (enterKeyHint) {
        EnterKeyHint.ENTER_KEY_HINT_ENTER -> ImeAction.Default
        EnterKeyHint.ENTER_KEY_HINT_DONE -> ImeAction.Done
        EnterKeyHint.ENTER_KEY_HINT_GO -> ImeAction.Go
        EnterKeyHint.ENTER_KEY_HINT_NEXT -> ImeAction.Next
        EnterKeyHint.ENTER_KEY_HINT_PREVIOUS -> ImeAction.Previous
        EnterKeyHint.ENTER_KEY_HINT_SEARCH -> ImeAction.Search
        EnterKeyHint.ENTER_KEY_HINT_SEND -> ImeAction.Send
        else ->
          when {
            isMultiline -> ImeAction.Default
            inputKind == InputType.INPUT_TYPE_SEARCH -> ImeAction.Search
            else -> ImeAction.Done
          }
      }
    val keyboardOptions =
      KeyboardOptions(
        capitalization = keyboardCapitalizationFor(capitalization),
        autoCorrectEnabled = node.autoCorrectVal(vp) ?: spellCheck,
        keyboardType = resolvedKeyboardType,
        imeAction = resolvedImeAction,
      )

    val focusRequester = remember { FocusRequester() }
    DisposableEffect(nodeId) {
      FocusRegistry.register(nodeId, focusRequester)
      onDispose { FocusRegistry.unregister(nodeId) }
    }
    if (node.autoFocusVal(vp) && !isDisabled) {
      LaunchedEffect(nodeId) { runCatching { focusRequester.requestFocus() } }
    }

    var isTouched by remember(nodeId) { mutableStateOf(false) }
    val rawValidationError =
      node.validateInputValue(vp, localText, context.stateStore, context.viewportState)
    val validationError = if (isTouched) rawValidationError else null

    // `onInput` on every edit and `onChange` on commit, like web's `input` / `change`, each with
    // `$event.value` (STATE_SEMANTICS.md §10).
    val dispatchTextAction: (String, String) -> Unit = { trigger, value ->
      val protoAction = node.findProtoAction(vp, trigger, viewportState = context.viewportState)
      if (protoAction != null) {
        handleProtoAction(
          action = protoAction,
          stateStore = context.stateStore,
          viewportState = context.viewportState,
          scope = coroutineScope,
          navigationListener = context.navigationListener,
          layoutCache = context.layoutCache,
          namespace = activeNamespace,
          onStateChanged = onStateChanged,
          actionKey = "${node.id}:$trigger",
          event = InteractionEvent.of("value" to value),
        )
      }
    }

    val dispatchInvalidIfNeeded: (String) -> String? = { value ->
      val err = node.validateInputValue(vp, value, context.stateStore, context.viewportState)
      if (err != null) {
        val protoOnInvalid =
          node.findProtoAction(vp, "onInvalid", viewportState = context.viewportState)
        if (protoOnInvalid != null) {
          val title = node.nodeTitleStr(vp)?.takeIf { it.isNotEmpty() } ?: err
          handleProtoAction(
            action = protoOnInvalid,
            stateStore = context.stateStore,
            viewportState = context.viewportState,
            scope = coroutineScope,
            navigationListener = context.navigationListener,
            layoutCache = context.layoutCache,
            namespace = activeNamespace,
            onStateChanged = onStateChanged,
            actionKey = "${node.id}:onInvalid",
            event =
              InteractionEvent.of("value" to value, "title" to title, "validationMessage" to err),
          )
        }
      }
      err
    }

    // The value `onChange` last committed: a blur commits only a changed value, like the DOM's
    // `change` event and iOS (STATE_SEMANTICS.md §10).
    val lastCommitted = remember(node.handle) { arrayOf(localText) }
    val commitText: () -> Unit = {
      if (!isMultiline) {
        isTouched = true
        if (stateKey != null) {
          lastExternalInputState[0] = localText
          context.writeControlState(stateKey, localText)
          onStateChanged?.invoke()
        }
        lastCommitted[0] = localText
        dispatchTextAction("onChange", localText)
        // The action key is the keyboard's Enter: `onKeyDown` / `onKeyUp` handlers that test
        // `e.key === 'Enter'` (TodoMVC's add) run with it, as on web and Flutter.
        for (trigger in listOf("onKeyDown", "onKeyUp")) {
          val keyAction = node.findProtoAction(vp, trigger, viewportState = context.viewportState)
          if (keyAction != null) {
            handleProtoAction(
              action = keyAction,
              stateStore = context.stateStore,
              viewportState = context.viewportState,
              scope = coroutineScope,
              navigationListener = context.navigationListener,
              layoutCache = context.layoutCache,
              namespace = activeNamespace,
              onStateChanged = onStateChanged,
              actionKey = "${node.id}:$trigger",
              event = InteractionEvent.of("key" to "Enter", "code" to "Enter", "value" to localText),
            )
          }
        }
        if (dispatchInvalidIfNeeded(localText) == null) {
          val protoOnSubmit =
            node.findProtoAction(vp, "onSubmit", viewportState = context.viewportState)
          if (protoOnSubmit != null) {
            handleProtoAction(
              action = protoOnSubmit,
              stateStore = context.stateStore,
              viewportState = context.viewportState,
              scope = coroutineScope,
              navigationListener = context.navigationListener,
              layoutCache = context.layoutCache,
              namespace = activeNamespace,
              onStateChanged = onStateChanged,
              actionKey = "${node.id}:onSubmit",
              event = InteractionEvent.of("value" to localText),
            )
          }
        }
        focusManager.clearFocus()
      }
    }

    // What losing focus does: write the bound state and fire `onChange` if the value changed
    // since the last commit (multiline fields have no commit key, so this is their commit). A tap
    // elsewhere runs it too, through `pendingBlurCommit`, before its own action
    // (`flushLiveFormDrafts`): Compose does not blur the field when another node is tapped, and
    // the DOM's `change` fires before the `click` that caused the blur.
    val commitOnBlur: () -> Unit = commitOnBlur@{
      if (context.stateStore.isClosed || context.viewportState.getRawHandleOrZero() == 0L) {
        return@commitOnBlur
      }
      isTouched = true
      if (stateKey != null) {
        lastExternalInputState[0] = localText
        context.writeControlState(stateKey, localText)
        onStateChanged?.invoke()
      }
      if (localText != lastCommitted[0]) {
        lastCommitted[0] = localText
        dispatchTextAction("onChange", localText)
      }
      dispatchInvalidIfNeeded(localText)
    }
    val latestCommitOnBlur = rememberUpdatedState(commitOnBlur)
    val pendingBlurCommit: () -> Unit = remember(nodeId) { { latestCommitOnBlur.value() } }
    DisposableEffect(nodeId, context.viewportState) {
      onDispose { context.viewportState.clearPendingInputCommit(pendingBlurCommit) }
    }

    val aetherColorScheme = env?.colorScheme ?: Theme.colorScheme
    val hasOwnBoxDecoration =
      (renderFlags and
        (RENDER_FLAG_HAS_BACKGROUND_COLOR or
          RENDER_FLAG_STYLE_BORDER or
          RENDER_FLAG_STYLE_PADDING)) != 0L
    val interactionText =
      if (env != null) env.interactionTextColor else LocalInteractionTextColor.current
    val inputTextColor =
      interactionText?.takeIf { it.ownerId == nodeId }?.color
        // A hovered / pressed ancestor's color when the input takes its color from it (CSS
        // inheritance), never in place of its own.
        ?: interactionText?.takeIf { node.takesTextColorFrom(it.ownerId, vp) }?.color
        ?: node.textColorVal(vp, context.viewportState, aetherColorScheme)
        ?: interactionText?.color
        ?: aetherColorScheme.onSurface
    val inputFontSize = node.resolvedFontSizeSp(vp, context.viewportState) ?: 14.sp
    // reset.css `input, textarea { font-family: inherit; font-size: inherit; line-height: inherit;
    // color: inherit }`: the core resolves the inherited family / size / line-height / color into
    // the input's style (`inherit_mask`); weight, style and letter-spacing are the input's own.
    val inputFontFamily = node.resolvedFontFamily(vp)
    val inputFontWeight = node.resolvedFontWeight(vp)
    val inputFontStyle = node.resolvedFontStyle(vp)
    val inputLetterSpacing = node.letterSpacingSp(vp, context.viewportState) ?: TextUnit.Unspecified
    val inputLineHeight = node.lineHeightEm(vp, context.viewportState) ?: TextUnit.Unspecified
    val inputTextStyle =
      androidx.compose.material3.LocalTextStyle.current.merge(
        androidx.compose.ui.text.TextStyle(
          color = inputTextColor,
          fontSize = inputFontSize,
          fontWeight = inputFontWeight,
          fontStyle = inputFontStyle,
          fontFamily = inputFontFamily,
          letterSpacing = inputLetterSpacing,
          lineHeight = inputLineHeight,
        )
      )
    val placeholderText = node.placeholderStr(vp)
    val labelText = node.labelStr(vp)?.takeIf { it.isNotEmpty() }
    val interactionSource = remember(nodeId) { MutableInteractionSource() }
    val visualTransformation =
      if (isPassword) PasswordVisualTransformation() else VisualTransformation.None
    // An unstyled field (no CSS background, border or padding: no `size` and no app class) is
    // Material 3's outlined field: a 4dp-cornered outline, 16dp side insets, and at least
    // `TextFieldDefaults.MinHeight` (56dp) tall unless CSS sets its height. When `label` is set,
    // `OutlinedTextFieldDefaults.DecorationBox` floats the label onto the notched outline on focus
    // or non-empty text, as stock M3 `OutlinedTextField` does. Web draws its own default `<input>`,
    // iOS its rounded border.
    val hasExplicitHeight = (renderFlags and RENDER_FLAG_HAS_EXPLICIT_HEIGHT) != 0L
    val hasFloatingLabel = !hasOwnBoxDecoration && labelText != null
    val defaultInputBoxModifier =
      if (hasOwnBoxDecoration) {
        Modifier.fillMaxWidth()
      } else {
        val borderColor =
          if (validationError != null) aetherColorScheme.error else aetherColorScheme.outline
        val m3Shape = RoundedCornerShape(4.dp)
        Modifier.fillMaxWidth()
          .then(
            if (hasExplicitHeight) Modifier
            else Modifier.heightIn(min = androidx.compose.material3.TextFieldDefaults.MinHeight)
          )
          .background(aetherColorScheme.surface, m3Shape)
          .then(Modifier.aetherBorder(1.dp, borderColor, 0, m3Shape))
          .padding(horizontal = 16.dp, vertical = 8.dp)
      }
    // `<input size>` / `<textarea cols>`: N `ch` wide plus the default box's 16dp side padding
    // (a stylesheet's own padding sits outside the field, in `layoutModifier`), unless CSS sizes
    // the field. Mirrors iOS `NativeTextField`.
    val columnWidth =
      rememberColumnFieldWidth(
        node = node,
        vp = vp,
        viewportState = context.viewportState,
        renderFlags = renderFlags,
        textStyle = inputTextStyle,
        horizontalPadding = if (hasOwnBoxDecoration) 0.dp else 32.dp,
      )

    // `<input list>`: the `<datalist>` options matching the text, under the focused field. Picking
    // one is an edit followed by a commit: the bound key, the form field, `onInput`, `onChange`.
    // Mirrors iOS `DatalistSuggestions`.
    val datalistOptions =
      if (node.datalistId(vp).isNotEmpty()) node.datalistOptionValues(vp) else emptyList()
    var isFieldFocused by remember(nodeId) { mutableStateOf(false) }
    var datalistDismissedFor by remember(nodeId) { mutableStateOf<String?>(null) }
    val datalistMatches =
      if (datalistOptions.isEmpty()) emptyList()
      else datalistSuggestions(datalistOptions, localText)
    val applySuggestion: (String) -> Unit = { suggestion ->
      textFieldValue =
        androidx.compose.ui.text.input.TextFieldValue(
          text = suggestion,
          selection = androidx.compose.ui.text.TextRange(suggestion.length),
        )
      if (resolvedFormName.isNotEmpty()) {
        context.viewportState.registerFormField(resolvedFormId, resolvedFormName, suggestion)
      }
      if (stateKey != null) {
        debounceJob?.cancel()
        lastExternalInputState[0] = suggestion
        context.writeControlState(stateKey, suggestion)
        onStateChanged?.invoke()
      }
      datalistDismissedFor = suggestion
      dispatchTextAction("onInput", suggestion)
      lastCommitted[0] = suggestion
      dispatchTextAction("onChange", suggestion)
    }

    androidx.compose.foundation.text.BasicTextField(
      value = textFieldValue,
      onValueChange = { rawTfv ->
        val rawValue = rawTfv.text
        val newValue =
          if (maxLength != null && rawValue.length > maxLength) rawValue.take(maxLength)
          else rawValue
        val newSelection =
          if (maxLength != null && rawValue.length > maxLength) {
            androidx.compose.ui.text.TextRange(
              rawTfv.selection.start.coerceAtMost(newValue.length),
              rawTfv.selection.end.coerceAtMost(newValue.length),
            )
          } else {
            rawTfv.selection
          }
        val textChanged = newValue != textFieldValue.text
        // Whether the field showed a validation error before this edit: touched (committed once)
        // and invalid. Read before `textFieldValue` takes the new text.
        val hadError =
          textChanged &&
            isTouched &&
            node.validateInputValue(
              vp,
              textFieldValue.text,
              context.stateStore,
              context.viewportState,
            ) != null
        textFieldValue =
          androidx.compose.ui.text.input.TextFieldValue(text = newValue, selection = newSelection)
        if (resolvedFormName.isNotEmpty()) {
          context.viewportState.registerFormField(resolvedFormId, resolvedFormName, newValue)
        }
        // ON_COMMIT never writes per keystroke, even with a debounce (web's `forms.ts` and iOS's
        // `NativeTextField` ignore `sync_debounce_ms` for commit-only inputs too).
        if (stateKey != null && syncAlways) {
          if (debounceMs > 0L) {
            debounceJob?.cancel()
            debounceJob = coroutineScope.launch {
              kotlinx.coroutines.delay(debounceMs)
              val debouncedText = textFieldValue.text
              lastExternalInputState[0] = debouncedText
              context.writeControlState(stateKey, debouncedText)
              onStateChanged?.invoke()
            }
          } else {
            lastExternalInputState[0] = newValue
            context.writeControlState(stateKey, newValue)
            onStateChanged?.invoke()
          }
        }
        if (textChanged) {
          if (
            hadError &&
              node.validateInputValue(vp, newValue, context.stateStore, context.viewportState) ==
                null
          ) {
            // "Reward Early": the edit that clears a shown validation error commits -- writes the
            // bound key and dispatches `onChange` -- so an error the app keeps in its own state
            // clears with it. Only that edit: other keystrokes leave `onChange` to the commit,
            // as web's `forms.ts` and iOS do.
            if (stateKey != null && !(syncAlways && debounceMs <= 0L)) {
              debounceJob?.cancel()
              lastExternalInputState[0] = newValue
              context.writeControlState(stateKey, newValue)
              onStateChanged?.invoke()
            }
            lastCommitted[0] = newValue
            dispatchTextAction("onChange", newValue)
          }
          dispatchTextAction("onInput", newValue)
        }
      },
      textStyle = inputTextStyle,
      // CSS `caret-color: auto`: the caret takes the input's text color (`currentColor`).
      cursorBrush = androidx.compose.ui.graphics.SolidColor(inputTextColor),
      enabled = !isDisabled && !pointerEventsNone,
      readOnly = isReadOnly,
      singleLine = !isMultiline,
      minLines = if (isMultiline && visibleLines != null) visibleLines else 1,
      maxLines =
        when {
          !isMultiline -> 1
          visibleLines != null -> visibleLines
          else -> Int.MAX_VALUE
        },
      visualTransformation = visualTransformation,
      interactionSource = interactionSource,
      keyboardOptions = keyboardOptions,
      keyboardActions = KeyboardActions(onDone = { commitText() }, onSearch = { commitText() }),
      decorationBox = { innerTextField ->
        if (hasFloatingLabel && labelText != null) {
          val m3FieldColors =
            androidx.compose.material3.OutlinedTextFieldDefaults.colors(
              focusedTextColor = inputTextColor,
              unfocusedTextColor = inputTextColor,
              disabledTextColor = inputTextColor,
              errorTextColor = inputTextColor,
              focusedContainerColor = aetherColorScheme.surface,
              unfocusedContainerColor = aetherColorScheme.surface,
              disabledContainerColor = aetherColorScheme.surface,
              errorContainerColor = aetherColorScheme.surface,
              cursorColor = inputTextColor,
              errorCursorColor = aetherColorScheme.error,
              focusedBorderColor = aetherColorScheme.primary,
              unfocusedBorderColor = aetherColorScheme.outline,
              errorBorderColor = aetherColorScheme.error,
              focusedLabelColor = aetherColorScheme.primary,
              unfocusedLabelColor = aetherColorScheme.onSurfaceVariant,
              errorLabelColor = aetherColorScheme.error,
              focusedPlaceholderColor = aetherColorScheme.onSurfaceVariant,
              unfocusedPlaceholderColor = aetherColorScheme.onSurfaceVariant,
              errorPlaceholderColor = aetherColorScheme.onSurfaceVariant,
            )
          Box(
            modifier =
              Modifier.fillMaxWidth()
                .then(
                  if (hasExplicitHeight) Modifier
                  else
                    Modifier.padding(top = 8.dp)
                      .defaultMinSize(
                        minWidth = androidx.compose.material3.OutlinedTextFieldDefaults.MinWidth,
                        minHeight = androidx.compose.material3.OutlinedTextFieldDefaults.MinHeight,
                      )
                )
          ) {
            androidx.compose.material3.OutlinedTextFieldDefaults.DecorationBox(
              value = textFieldValue.text,
              innerTextField = innerTextField,
              enabled = !isDisabled,
              singleLine = !isMultiline,
              visualTransformation = visualTransformation,
              interactionSource = interactionSource,
              isError = validationError != null,
              label = {
                Text(
                  text = labelText,
                  maxLines = 1,
                  overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                )
              },
              placeholder =
                placeholderText?.let { ph ->
                  {
                    Text(
                      text = ph,
                      fontSize = inputFontSize,
                      fontWeight = inputFontWeight,
                      fontStyle = inputFontStyle,
                      fontFamily = inputFontFamily,
                      letterSpacing = inputLetterSpacing,
                      lineHeight = inputLineHeight,
                      maxLines = if (isMultiline) Int.MAX_VALUE else 1,
                      overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
                    )
                  }
                },
              colors = m3FieldColors,
            )
            if (datalistOptions.isNotEmpty()) {
              DatalistSuggestionsMenu(
                expanded = isFieldFocused && datalistDismissedFor != localText,
                suggestions = datalistMatches,
                colorScheme = aetherColorScheme,
                onDismiss = { datalistDismissedFor = localText },
                onPick = applySuggestion,
              )
            }
          }
        } else {
          Box(
            modifier = defaultInputBoxModifier,
            contentAlignment = if (isMultiline) Alignment.TopStart else Alignment.CenterStart,
          ) {
            if (textFieldValue.text.isEmpty() && placeholderText != null) {
              // `::placeholder` inherits the input's typography; only its color differs.
              Text(
                text = placeholderText,
                color = aetherColorScheme.onSurfaceVariant,
                fontSize = inputFontSize,
                fontWeight = inputFontWeight,
                fontStyle = inputFontStyle,
                fontFamily = inputFontFamily,
                letterSpacing = inputLetterSpacing,
                lineHeight = inputLineHeight,
                maxLines = if (isMultiline) Int.MAX_VALUE else 1,
                overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis,
              )
            }
            innerTextField()
            if (datalistOptions.isNotEmpty()) {
              // Anchored to the field's box; non-focusable, so the field keeps focus and keyboard.
              DatalistSuggestionsMenu(
                expanded = isFieldFocused && datalistDismissedFor != localText,
                suggestions = datalistMatches,
                colorScheme = aetherColorScheme,
                onDismiss = { datalistDismissedFor = localText },
                onPick = applySuggestion,
              )
            }
          }
        }
      },
      modifier =
        layoutModifier
          .then(
            if (hasFloatingLabel) {
              Modifier.semantics(mergeDescendants = true) {}
            } else if (hasOwnBoxDecoration && labelText != null && node.a11yLabel(vp).isEmpty()) {
              Modifier.semantics { contentDescription = labelText }
            } else {
              Modifier
            }
          )
          // A stretched slot (a column's cross axis) keeps the field at its column width, at the
          // start, as iOS's fixed `.frame(width:)` does.
          .then(
            if (columnWidth != null) {
              Modifier.wrapContentWidth(Alignment.Start).width(columnWidth)
            } else {
              Modifier
            }
          )
          .then(
            if (autofillType != null) {
              Modifier.semantics { setAutofillContentType(autofillType) }
            } else {
              Modifier
            }
          )
          .then(
            if (validationError != null) Modifier.semantics { error(validationError) } else Modifier
          )
          .focusRequester(focusRequester)
          .onFocusChanged { focusState ->
            isFieldFocused = focusState.isFocused
            if (focusState.isFocused) {
              hasGainedFocus = true
              context.viewportState.setPendingInputCommit(pendingBlurCommit)
            }
            if (!focusState.isFocused && hasGainedFocus) {
              context.viewportState.clearPendingInputCommit(pendingBlurCommit)
              commitOnBlur()
            }
          },
    )
  }

  val checkboxBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    val stateKey = node.inputStateKeyStr(vp)
    val isDisabled = node.disabledVal(vp)
    val pointerEventsNone = node.isPointerEventsNone(vp)

    val checkedVal =
      if (stateKey != null && stateKey.isNotEmpty()) {
        context.observeControlState(stateKey).value == "true"
      } else {
        val fieldKey = node.formFieldNameStr(vp).takeIf { it.isNotEmpty() }
        fieldKey?.let { context.observeControlState(it).value }?.let { it == "true" }
          ?: (node.checkedVal(vp) ?: false)
      }

    var localOverrideHandle by remember { mutableLongStateOf(INVALID_NODE_HANDLE) }
    var localOverrideChecked by remember { mutableStateOf(false) }
    var lastObservedChecked by remember { mutableStateOf(checkedVal) }
    if (localOverrideHandle != node.handle || lastObservedChecked != checkedVal) {
      localOverrideHandle = INVALID_NODE_HANDLE
      lastObservedChecked = checkedVal
    }
    val isChecked = if (localOverrideHandle == node.handle) localOverrideChecked else checkedVal

    val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
    val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
    val androidContext = env?.androidContext ?: LocalContext.current
    val engine = if (env != null) env.engine else LocalEngine.current
    val activePath = env?.activePath ?: LocalActivePath.current
    val labelText = node.labelStr(vp)
    val checkboxScheme = env?.colorScheme ?: Theme.colorScheme
    // The theme's primary unless `accent-color` says otherwise (web: `accent-color:
    // var(--color-primary)`), never M3's baseline purple.
    val accent = node.accentColorVal(vp, context.viewportState, checkboxScheme)
    val colors =
      CheckboxDefaults.colors(
        checkedColor = accent ?: checkboxScheme.primary,
        checkmarkColor = checkboxScheme.onPrimary,
        uncheckedColor = checkboxScheme.onSurfaceVariant,
      )

    val onToggle: (Boolean) -> Unit = { newVal ->
      localOverrideHandle = node.handle
      localOverrideChecked = newVal
      if (stateKey != null && stateKey.isNotEmpty()) {
        context.writeControlState(stateKey, newVal.toString())
        onStateChanged?.invoke()
      } else {
        node
          .formFieldNameStr(vp)
          .takeIf { it.isNotEmpty() }
          ?.let { fieldKey ->
            context.viewportState.registerFormField(
              node.owningFormId(vp),
              fieldKey,
              newVal.toString(),
            )
          }
      }
      val protoChangeAction =
        node.findProtoAction(vp, "onChange", "onClick", viewportState = context.viewportState)
      if (protoChangeAction != null) {
        handleProtoAction(
          action = protoChangeAction,
          stateStore = context.stateStore,
          scope = context.scope,
          navigationListener = context.navigationListener,
          layoutCache = context.layoutCache,
          namespace = activeNamespace,
          context = androidContext,
          onStateChanged = onStateChanged,
          engine = engine,
          viewportState = context.viewportState,
          currentPath = activePath,
          actionKey = "${node.id(vp)}:onChange",
          event = InteractionEvent.of("value" to newVal, "checked" to newVal),
        )
      }
    }

    if (!labelText.isNullOrEmpty()) {
      Row(
        verticalAlignment = androidx.compose.ui.Alignment.CenterVertically,
        modifier =
          if (pointerEventsNone) {
            layoutModifier
          } else {
            layoutModifier.toggleable(
              value = isChecked,
              enabled = !isDisabled,
              role = Role.Checkbox,
              onValueChange = onToggle,
            )
          },
      ) {
        Checkbox(
          checked = isChecked,
          onCheckedChange = null,
          enabled = !isDisabled,
          colors = colors,
          modifier = Modifier.size(20.dp),
        )
        Spacer(modifier = Modifier.width(8.dp))
        ControlLabelText(node, vp, labelText, context.viewportState)
      }
    } else {
      val cssSized = isControlCssSized(node, vp, context.viewportState)
      CompositionLocalProvider(
        androidx.compose.material3.LocalMinimumInteractiveComponentSize provides
          if (cssSized) 0.dp else 20.dp
      ) {
        Checkbox(
          checked = isChecked,
          onCheckedChange = if (pointerEventsNone) null else onToggle,
          enabled = !isDisabled,
          colors = colors,
          modifier = layoutModifier,
        )
      }
    }
  }

  register("CHECKBOX", checkboxBuilder)

  val radioButtonBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    val stateKey = node.inputStateKeyStr(vp)
    val nodeValue = node.textValueStr(vp) ?: ""
    val isDisabled = node.disabledVal(vp)
    val pointerEventsNone = node.isPointerEventsNone(vp)
    val isSelectedVal =
      if (stateKey != null && stateKey.isNotEmpty()) {
        val stateVal = context.observeControlState(stateKey).value
        if (nodeValue.isNotEmpty()) stateVal == nodeValue else stateVal == "true"
      } else {
        val fieldVal =
          node
            .formFieldNameStr(vp)
            .takeIf { it.isNotEmpty() }
            ?.let { context.observeControlState(it).value }
        if (fieldVal != null) {
          if (nodeValue.isNotEmpty()) fieldVal == nodeValue else fieldVal == "true"
        } else {
          node.checkedVal(vp) ?: false
        }
      }
    var localOverrideHandle by remember { mutableLongStateOf(INVALID_NODE_HANDLE) }
    var localOverrideSelected by remember { mutableStateOf(false) }
    var lastObservedSelected by remember { mutableStateOf(isSelectedVal) }
    if (localOverrideHandle != node.handle || lastObservedSelected != isSelectedVal) {
      localOverrideHandle = INVALID_NODE_HANDLE
      lastObservedSelected = isSelectedVal
    }
    val isSelected =
      if (localOverrideHandle == node.handle) localOverrideSelected else isSelectedVal

    val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
    val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
    val androidContext = env?.androidContext ?: LocalContext.current
    val engine = if (env != null) env.engine else LocalEngine.current
    val activePath = env?.activePath ?: LocalActivePath.current
    val radioScheme = env?.colorScheme ?: Theme.colorScheme
    val accent = node.accentColorVal(vp, context.viewportState, radioScheme)
    val colors =
      RadioButtonDefaults.colors(
        selectedColor = accent ?: radioScheme.primary,
        unselectedColor = radioScheme.onSurfaceVariant,
      )

    val cssSized = isControlCssSized(node, vp, context.viewportState)
    CompositionLocalProvider(
      androidx.compose.material3.LocalMinimumInteractiveComponentSize provides
        if (cssSized) 0.dp else 20.dp
    ) {
      RadioButton(
        selected = isSelected,
        colors = colors,
        onClick =
          if (pointerEventsNone) {
            null
          } else {
            {
              if (!isSelected) {
                localOverrideHandle = node.handle
                localOverrideSelected = true
                val newVal = if (nodeValue.isNotEmpty()) nodeValue else "true"
                if (stateKey != null && stateKey.isNotEmpty()) {
                  context.writeControlState(stateKey, newVal)
                  onStateChanged?.invoke()
                } else {
                  node
                    .formFieldNameStr(vp)
                    .takeIf { it.isNotEmpty() }
                    ?.let { fieldKey ->
                      context.viewportState.registerFormField(node.owningFormId(vp), fieldKey, newVal)
                    }
                }
              }
              val protoClickAction =
                node.findProtoAction(
                  vp,
                  "onClick",
                  "onPress",
                  "onChange",
                  viewportState = context.viewportState,
                )
              if (protoClickAction != null) {
                handleProtoAction(
                  action = protoClickAction,
                  stateStore = context.stateStore,
                  scope = context.scope,
                  navigationListener = context.navigationListener,
                  layoutCache = context.layoutCache,
                  namespace = activeNamespace,
                  context = androidContext,
                  onStateChanged = onStateChanged,
                  engine = engine,
                  viewportState = context.viewportState,
                  currentPath = activePath,
                  actionKey = "${node.id(vp)}:onClick",
                )
              }
            }
          },
        enabled = !isDisabled,
        modifier = layoutModifier,
      )
    }
  }

  register("RADIO_BUTTON", radioButtonBuilder)

  // --- Standard Component Expansion ---
  val buttonBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val lean = PerfFlags.leanComposeNode
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    val renderFlags = if (lean) node.renderFlags(vp) else UNKNOWN_RENDER_FLAGS
    RenderButtonNode(
      node = node,
      vp = vp,
      renderFlags = renderFlags,
      layoutModifier = layoutModifier,
      viewportState = context.viewportState,
      stateStore = context.stateStore,
      layoutCache = context.layoutCache,
      navigationListener = context.navigationListener,
      env = env,
    )
  }

  register("BUTTON", buttonBuilder)

  val switchBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    val stateKey = node.inputStateKeyStr(vp) ?: ""
    val isDisabled = node.disabledVal(vp)
    val pointerEventsNone = node.isPointerEventsNone(vp)
    val isCheckedVal =
      if (stateKey.isNotEmpty()) {
        context.observeControlState(stateKey).value == "true"
      } else {
        val fieldKey = node.formFieldNameStr(vp).takeIf { it.isNotEmpty() }
        fieldKey?.let { context.observeControlState(it).value }?.let { it == "true" }
          ?: (node.checkedVal(vp) ?: false)
      }
    var localOverrideHandle by remember { mutableLongStateOf(INVALID_NODE_HANDLE) }
    var localOverrideChecked by remember { mutableStateOf(false) }
    var lastObservedChecked by remember { mutableStateOf(isCheckedVal) }
    if (localOverrideHandle != node.handle || lastObservedChecked != isCheckedVal) {
      localOverrideHandle = INVALID_NODE_HANDLE
      lastObservedChecked = isCheckedVal
    }
    val activeChecked =
      if (localOverrideHandle == node.handle) localOverrideChecked else isCheckedVal
    val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
    val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
    val androidContext = env?.androidContext ?: LocalContext.current
    val engine = if (env != null) env.engine else LocalEngine.current
    val activePath = env?.activePath ?: LocalActivePath.current
    val labelText = node.labelStr(vp)
    val switchScheme = env?.colorScheme ?: Theme.colorScheme
    // Web: a checked switch's track is `var(--color-primary)` (or `accent-color`) with a white
    // thumb; an unchecked one sits on the surface container.
    val accent = node.accentColorVal(vp, context.viewportState, switchScheme)
    val checkedTrack = accent ?: switchScheme.primary
    val colors =
      SwitchDefaults.colors(
        checkedThumbColor = switchScheme.onPrimary,
        checkedTrackColor = checkedTrack,
        checkedBorderColor = checkedTrack,
        uncheckedThumbColor = switchScheme.outline,
        uncheckedTrackColor = switchScheme.surfaceContainerHigh,
        uncheckedBorderColor = switchScheme.outline,
      )

    val onToggle: (Boolean) -> Unit = { newVal ->
      localOverrideHandle = node.handle
      localOverrideChecked = newVal
      if (stateKey.isNotEmpty()) {
        context.writeControlState(stateKey, newVal.toString())
        onStateChanged?.invoke()
      } else {
        node
          .formFieldNameStr(vp)
          .takeIf { it.isNotEmpty() }
          ?.let { fieldKey ->
            context.viewportState.registerFormField(
              node.owningFormId(vp),
              fieldKey,
              newVal.toString(),
            )
          }
      }
      val protoChangeAction =
        node.findProtoAction(vp, "onChange", viewportState = context.viewportState)
      if (protoChangeAction != null) {
        handleProtoAction(
          action = protoChangeAction,
          stateStore = context.stateStore,
          scope = context.scope,
          navigationListener = context.navigationListener,
          layoutCache = context.layoutCache,
          namespace = activeNamespace,
          context = androidContext,
          onStateChanged = onStateChanged,
          engine = engine,
          viewportState = context.viewportState,
          currentPath = activePath,
          actionKey = "${node.id(vp)}:onChange",
          event = InteractionEvent.of("value" to newVal, "checked" to newVal),
        )
      }
    }

    if (!labelText.isNullOrEmpty()) {
      Row(
        verticalAlignment = androidx.compose.ui.Alignment.CenterVertically,
        modifier =
          if (pointerEventsNone) {
            layoutModifier
          } else {
            layoutModifier.toggleable(
              value = activeChecked,
              enabled = !isDisabled,
              role = Role.Switch,
              onValueChange = onToggle,
            )
          },
      ) {
        Switch(
          checked = activeChecked,
          onCheckedChange = null,
          enabled = !isDisabled,
          colors = colors,
        )
        Spacer(modifier = Modifier.width(8.dp))
        ControlLabelText(node, vp, labelText, context.viewportState)
      }
    } else {
      // Laid out at its own 32dp track height, not M3's 48dp minimum interactive size: web's
      // `.ae-switch` is 28px tall and iOS's switch 31pt, so the 48dp box made a row holding a
      // switch taller on Android only. The touch target stays 48dp: Compose extends pointer
      // hit-testing of a smaller node to `ViewConfiguration.minimumTouchTargetSize`.
      CompositionLocalProvider(
        androidx.compose.material3.LocalMinimumInteractiveComponentSize provides 0.dp
      ) {
        Switch(
          checked = activeChecked,
          onCheckedChange = if (pointerEventsNone) null else onToggle,
          enabled = !isDisabled,
          colors = colors,
          modifier = layoutModifier,
        )
      }
    }
  }

  register("SWITCH", switchBuilder)

  val sliderBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    val stateKey = node.inputStateKeyStr(vp) ?: ""
    val isDisabled = node.disabledVal(vp)
    val pointerEventsNone = node.isPointerEventsNone(vp)
    // Web parity (<input type="range">): max defaults to 100 and step to 1 when unset; an
    // explicit `value_step` of 0 means `step="any"` (continuous).
    val (minVal, maxVal) =
      sanitizeNumericRange(node.minNumberVal(vp)?.toFloat(), node.maxNumberVal(vp)?.toFloat())
    val explicitStep = node.stepVal(vp)?.toFloat()
    val stepVal = explicitStep ?: 1f
    val currentVal =
      if (stateKey.isNotEmpty()) {
        context.observeControlState(stateKey).value?.toFloatOrNull() ?: minVal
      } else {
        val fieldKey = node.formFieldNameStr(vp).takeIf { it.isNotEmpty() }
        fieldKey?.let { context.observeControlState(it).value?.toFloatOrNull() }
          ?: node.textValueStr(vp)?.toFloatOrNull()
          ?: minVal
      }
    val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
    val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
    val androidContext = env?.androidContext ?: LocalContext.current
    val engine = if (env != null) env.engine else LocalEngine.current
    val activePath = env?.activePath ?: LocalActivePath.current

    // Web parity: a browser's `<input type="range" step>` snaps without drawing ticks, so tick
    // marks are drawn only for `slider_tick_visibility` ALWAYS (3); `quantize` below snaps the
    // emitted value to the step either way.
    val tickVisibility = node.sliderTickVisibilityVal(vp)
    val steps =
      if (tickVisibility == 3 && stepVal > 0f && (maxVal - minVal) > stepVal) {
        ((maxVal - minVal) / stepVal).toInt() - 1
      } else {
        0
      }
    fun quantize(v: Float): Float =
      if (stepVal > 0f)
        (minVal + Math.round((v - minVal) / stepVal) * stepVal).coerceIn(minVal, maxVal)
      else v
    val sliderScheme = env?.colorScheme ?: Theme.colorScheme
    val accent = node.accentColorVal(vp, context.viewportState, sliderScheme)
    val activeColor = accent ?: sliderScheme.primary
    val colors =
      if (pointerEventsNone && !isDisabled) {
        SliderDefaults.colors(
          thumbColor = activeColor,
          activeTrackColor = activeColor,
          inactiveTrackColor = sliderScheme.surfaceContainerHigh,
          activeTickColor = sliderScheme.onPrimary,
          inactiveTickColor = activeColor,
          disabledThumbColor = activeColor,
          disabledActiveTrackColor = activeColor,
          disabledInactiveTrackColor = sliderScheme.surfaceContainerHigh,
          disabledActiveTickColor = sliderScheme.onPrimary,
          disabledInactiveTickColor = activeColor,
        )
      } else {
        SliderDefaults.colors(
          thumbColor = activeColor,
          activeTrackColor = activeColor,
          inactiveTrackColor = sliderScheme.surfaceContainerHigh,
          activeTickColor = sliderScheme.onPrimary,
          inactiveTickColor = activeColor,
        )
      }

    val cssSized = isControlCssSized(node, vp, context.viewportState)
    val minInteractiveSize =
      if (cssSized) 0.dp
      else androidx.compose.material3.LocalMinimumInteractiveComponentSize.current
    val nodeId = node.id(vp)
    fun dispatchSliderTrigger(trigger: String, event: InteractionEvent) {
      val protoAction =
        node.findProtoAction(vp, trigger, viewportState = context.viewportState) ?: return
      handleProtoAction(
        action = protoAction,
        stateStore = context.stateStore,
        scope = context.scope,
        navigationListener = context.navigationListener,
        layoutCache = context.layoutCache,
        namespace = activeNamespace,
        context = androidContext,
        onStateChanged = onStateChanged,
        engine = engine,
        viewportState = context.viewportState,
        currentPath = activePath,
        actionKey = "$nodeId:$trigger",
        event = event,
      )
    }

    val rangeEndKey = node.sliderRangeEndKey(vp)
    val minDistance =
      if (node.hasSliderMinDistance(vp)) node.sliderMinDistance(vp).toDouble() else 0.0
    CompositionLocalProvider(
      androidx.compose.material3.LocalMinimumInteractiveComponentSize provides minInteractiveSize
    ) {
      if (rangeEndKey.isNotEmpty()) {
        val rawEnd =
          context.observeControlState(rangeEndKey).value?.toFloatOrNull() ?: maxVal
        val (clampedStart, clampedEnd) =
          RangeSliderMath.clampRange(
            start = currentVal.toDouble(),
            end = rawEnd.toDouble(),
            min = minVal.toDouble(),
            max = maxVal.toDouble(),
            step = stepVal.toDouble(),
            minDistance = minDistance,
            movedStart = false,
          )
        val latestRange = remember(nodeId) { doubleArrayOf(clampedStart, clampedEnd) }
        val rangeDragging = remember(nodeId) { booleanArrayOf(false) }
        androidx.compose.runtime.SideEffect {
          if (!rangeDragging[0]) {
            latestRange[0] = clampedStart
            latestRange[1] = clampedEnd
          }
        }
        androidx.compose.material3.RangeSlider(
          value = clampedStart.toFloat()..clampedEnd.toFloat(),
          valueRange = minVal..maxVal,
          steps = steps,
          colors = colors,
          enabled = !isDisabled && !pointerEventsNone,
          onValueChange = { range ->
            rangeDragging[0] = true
            val movedStart = kotlin.math.abs(range.start - latestRange[0].toFloat()) >=
              kotlin.math.abs(range.endInclusive - latestRange[1].toFloat())
            val (ns, ne) =
              RangeSliderMath.clampRange(
                start = range.start.toDouble(),
                end = range.endInclusive.toDouble(),
                min = minVal.toDouble(),
                max = maxVal.toDouble(),
                step = stepVal.toDouble(),
                minDistance = minDistance,
                movedStart = movedStart,
              )
            latestRange[0] = ns
            latestRange[1] = ne
            if (stateKey.isNotEmpty()) {
              context.writeControlState(stateKey, ns.toFloat().toString())
            }
            context.writeControlState(rangeEndKey, ne.toFloat().toString())
            onStateChanged?.invoke()
            dispatchSliderTrigger("onInput", InteractionEvent.of("start" to ns, "end" to ne))
          },
          onValueChangeFinished = {
            rangeDragging[0] = false
            dispatchSliderTrigger(
              "onChange",
              InteractionEvent.of("start" to latestRange[0], "end" to latestRange[1]),
            )
          },
          modifier = layoutModifier,
        )
      } else {
        val clampedVal = currentVal.coerceIn(minVal, maxVal)
        val latestVal = remember(nodeId) { floatArrayOf(clampedVal) }
        val sliderDragging = remember(nodeId) { booleanArrayOf(false) }
        androidx.compose.runtime.SideEffect {
          if (!sliderDragging[0]) {
            latestVal[0] = clampedVal
          }
        }
        Slider(
          value = clampedVal,
          valueRange = minVal..maxVal,
          steps = steps,
          colors = colors,
          onValueChange = { rawVal ->
            sliderDragging[0] = true
            val newVal = quantize(rawVal)
            latestVal[0] = newVal
            if (stateKey.isNotEmpty()) {
              context.writeControlState(stateKey, newVal.toString())
              onStateChanged?.invoke()
            } else {
              node
                .formFieldNameStr(vp)
                .takeIf { it.isNotEmpty() }
                ?.let { fieldKey ->
                  context.viewportState.registerFormField(
                    node.owningFormId(vp),
                    fieldKey,
                    newVal.toString(),
                  )
                }
            }
            dispatchSliderTrigger("onInput", InteractionEvent.of("value" to newVal.toDouble()))
          },
          onValueChangeFinished = {
            sliderDragging[0] = false
            dispatchSliderTrigger("onChange", InteractionEvent.of("value" to latestVal[0].toDouble()))
          },
          enabled = !isDisabled && !pointerEventsNone,
          modifier = layoutModifier,
        )
      }
    }
  }

  register("SLIDER", sliderBuilder)

  val progressBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    val valAttr = node.progressVal(vp) ?: node.textValueStr(vp)?.toFloatOrNull()
    val maxAttr = node.maxNumberVal(vp)?.toFloat() ?: 100f
    // The native M3 indicator in the theme's colors: the node's accent color, else its text color,
    // else the theme's primary, over its `surface-container` (web's `<progress>` colors; the flat
    // painter's too).
    val aetherColorScheme = env?.colorScheme ?: Theme.colorScheme
    val color =
      node.accentColorVal(vp, context.viewportState, aetherColorScheme)
        ?: node.textColorVal(vp, context.viewportState, aetherColorScheme)
        ?: aetherColorScheme.primary

    if (node.progressStyleVal(vp) == ProgressStyle.PROGRESS_STYLE_CIRCULAR) {
      // `<ActivityIndicator>`: the indeterminate (or determinate) ring.
      // A fixed-size ring at the start of a stretched slot, as web's fixed-size element is.
      val ringModifier =
        layoutModifier
          .wrapContentSize(Alignment.CenterStart)
          .size(spinnerDiameter(node.sizeVal(vp)))
      if (valAttr != null) {
        val fraction = if (maxAttr > 0f) (valAttr / maxAttr).coerceIn(0f, 1f) else 0f
        CircularProgressIndicator(
          progress = { fraction },
          modifier = ringModifier,
          color = color,
          trackColor = aetherColorScheme.surfaceContainer,
        )
      } else {
        CircularProgressIndicator(modifier = ringModifier, color = color)
      }
    } else {
      // A `<progress>` is a bar, a moving one when indeterminate, as in a browser; not a spinner.
      val fraction = valAttr?.let { if (maxAttr > 0f) (it / maxAttr).coerceIn(0f, 1f) else 0f }
      LinearProgress(
        fraction = fraction,
        modifier = layoutModifier,
        color = color,
        trackColor = aetherColorScheme.surfaceContainer,
      )
    }
  }
  register("PROGRESS", progressBuilder)

  val dropdownBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    val stateKey = node.inputStateKeyStr(vp) ?: ""
    val isDisabled = node.disabledVal(vp)
    val pointerEventsNone = node.isPointerEventsNone(vp)
    val allowsMultiple = node.allowsMultipleSelectionVal(vp)
    // Web renders every `select_options` entry, empty label included (html.rs:4394-4419): a
    // blank first option is the conventional "nothing selected" row.
    val options = node.selectOptionsListKeepingEmptyLabels(vp)
    // Selected value comes from `text_value` (html.rs:4386), else the options marked `is_selected`
    // (web's `<option selected>`; all of them for a multiple select). Without a state key the
    // picker remembers the user's choice locally (like a native `<select>`) until the layout sends
    // a different `text_value`. Mirrors iOS `PickerView`.
    val staticSelected =
      node.textValueStr(vp) ?: node.initiallySelectedOptionValue(vp, allowsMultiple) ?: ""
    val observedFieldSelected =
      if (stateKey.isEmpty()) {
        node
          .formFieldNameStr(vp)
          .takeIf { it.isNotEmpty() }
          ?.let { context.observeControlState(it).value }
      } else {
        null
      }
    var localSelected by
      remember(node.id(vp), staticSelected, observedFieldSelected) { mutableStateOf<String?>(null) }
    val selected =
      if (stateKey.isNotEmpty()) {
        context.observeControlState(stateKey).value ?: staticSelected
      } else {
        localSelected ?: observedFieldSelected ?: staticSelected
      }
    // The button shows what the user recognises, not what gets submitted.
    val selectedLabel =
      if (allowsMultiple && selected.contains(",")) {
        selected
          .split(",")
          .map { it.trim() }
          .filter { it.isNotEmpty() }
          .joinToString(", ") { v -> options.firstOrNull { it.value == v }?.label ?: v }
      } else {
        options.firstOrNull { it.value == selected }?.label ?: selected
      }
    var expanded by remember(node.id(vp)) { mutableStateOf(false) }
    val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
    val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
    val androidContext = env?.androidContext ?: LocalContext.current
    val engine = if (env != null) env.engine else LocalEngine.current
    val activePath = env?.activePath ?: LocalActivePath.current
    val nodeId = node.id(vp)
    val variant = node.variantVal(vp)
    val aetherColorScheme = env?.colorScheme ?: Theme.colorScheme
    val viewportState = context.viewportState
    val typedBg = node.backgroundColorVal(vp, viewportState, aetherColorScheme)
    val typedFg = node.textColorVal(vp, viewportState, aetherColorScheme)
    val typedBorder = node.borderVal(vp, viewportState, aetherColorScheme)
    val typedRadius = node.cornerRadiusDp(vp, viewportState)
    val resolvedPadding = node.paddingInsets(vp, viewportState)
    val isCompactGhostPicker = variant == ComponentVariant.COMPONENT_VARIANT_GHOST
    val explicitHeight = node.heightDp(vp, viewportState)
    val explicitMaxHeight = node.maxHeightDp(vp, viewportState)
    val cssSized =
      node.minHeightDp(vp, viewportState) != null ||
        explicitHeight != null ||
        explicitMaxHeight != null
    val isCompactCssHeight =
      (explicitHeight != null && explicitHeight <= 30.dp) ||
        (explicitMaxHeight != null && explicitMaxHeight <= 30.dp)
    val shape =
      when {
        typedRadius != null -> RoundedCornerShape(typedRadius)
        isCompactGhostPicker -> RoundedCornerShape(6.dp)
        else -> RoundedCornerShape(8.dp)
      }
    val border =
      if (typedBorder != null && typedBorder.width > 0.dp)
        BorderStroke(typedBorder.width, typedBorder.color)
      else if (!isCompactGhostPicker && variant == ComponentVariant.COMPONENT_VARIANT_UNSPECIFIED)
        BorderStroke(1.dp, aetherColorScheme.outlineVariant)
      else null
    val contentPadding =
      when {
        isCompactGhostPicker && resolvedPadding == null ->
          PaddingValues(horizontal = 6.dp, vertical = 0.dp)
        resolvedPadding != null ->
          PaddingValues(
            start = resolvedPadding.left?.dp?.coerceAtLeast(0.dp) ?: 0.dp,
            top = resolvedPadding.top?.dp?.coerceAtLeast(0.dp) ?: 0.dp,
            end = resolvedPadding.right?.dp?.coerceAtLeast(0.dp) ?: 0.dp,
            bottom = resolvedPadding.bottom?.dp?.coerceAtLeast(0.dp) ?: 0.dp,
          )
        isCompactCssHeight -> PaddingValues(horizontal = 12.dp, vertical = 0.dp)
        else -> PaddingValues(horizontal = 12.dp, vertical = 8.dp)
      }
    val buttonModifier =
      when {
        isCompactGhostPicker && !cssSized ->
          Modifier.height(32.dp).heightIn(min = 1.dp).widthIn(min = 1.dp)
        cssSized -> Modifier.heightIn(min = 1.dp).widthIn(min = 1.dp)
        else -> Modifier
      }
    val resolvedContainerColor =
      typedBg
        ?: when (variant) {
          ComponentVariant.COMPONENT_VARIANT_PRIMARY -> aetherColorScheme.primary
          ComponentVariant.COMPONENT_VARIANT_SECONDARY -> aetherColorScheme.secondaryContainer
          ComponentVariant.COMPONENT_VARIANT_OUTLINE,
          ComponentVariant.COMPONENT_VARIANT_GHOST -> Color.Transparent
          ComponentVariant.COMPONENT_VARIANT_DESTRUCTIVE -> aetherColorScheme.error
          else -> if (isCompactGhostPicker) Color.Transparent else aetherColorScheme.surface
        }
    val resolvedContentColor =
      typedFg
        ?: when (variant) {
          ComponentVariant.COMPONENT_VARIANT_PRIMARY -> aetherColorScheme.onPrimary
          ComponentVariant.COMPONENT_VARIANT_SECONDARY -> aetherColorScheme.onSecondaryContainer
          ComponentVariant.COMPONENT_VARIANT_OUTLINE,
          ComponentVariant.COMPONENT_VARIANT_GHOST ->
            if (isCompactGhostPicker) aetherColorScheme.onSurfaceVariant
            else aetherColorScheme.primary
          ComponentVariant.COMPONENT_VARIANT_DESTRUCTIVE -> aetherColorScheme.onError
          else -> aetherColorScheme.onSurface
        }
    val pickerLabelText =
      if (selectedLabel.isNotEmpty()) {
        selectedLabel
      } else {
        node.placeholderStr(vp) ?: "Select Option"
      }
    val pickerFontSize =
      node.resolvedFontSizeSp(vp, viewportState) ?: (if (isCompactGhostPicker) 13.sp else 14.sp)
    val pickerFontWeight =
      node.resolvedFontWeight(vp) ?: if (isCompactGhostPicker) FontWeight.SemiBold else null
    val renderFlags = node.renderFlags(vp)
    val fillsPickerWidth =
      !isCompactGhostPicker &&
        (shouldFillWidthForNode(
          node = node,
          parentHandle = context.parentHandle,
          vp = vp,
          nodeRenderFlags = renderFlags,
        ) ||
          node.widthDp(vp, viewportState) != null ||
          node.widthFraction(vp) != null ||
          // A row item with `flex-grow` is stretched along the row: keep the chevron trailing.
          (node.flexGrowVal(vp) ?: 0f) > 0f)
    val chevronSize = if (isCompactGhostPicker) 10.dp else 12.dp
    // reset.css `select { font-family: inherit; line-height: inherit }` (resolved into the
    // picker's style by the core), plus its own style and letter-spacing.
    val buttonContent: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit = {
      Text(
        text = pickerLabelText,
        modifier = if (fillsPickerWidth) Modifier.weight(1f) else Modifier,
        fontSize = pickerFontSize,
        fontWeight = pickerFontWeight,
        fontStyle = node.resolvedFontStyle(vp),
        fontFamily = node.resolvedFontFamily(vp),
        letterSpacing = node.letterSpacingSp(vp, viewportState) ?: TextUnit.Unspecified,
        lineHeight = node.lineHeightEm(vp, viewportState) ?: TextUnit.Unspecified,
        maxLines = if (isCompactGhostPicker) 1 else Int.MAX_VALUE,
        softWrap = !isCompactGhostPicker,
      )
      Spacer(modifier = Modifier.width(if (isCompactGhostPicker) 4.dp else 8.dp))
      Spacer(
        modifier =
          Modifier.size(chevronSize).drawBehind {
            val strokePx = 1.75.dp.toPx()
            val w = size.width
            val h = size.height
            val yEdge = if (expanded) h * 0.65f else h * 0.35f
            val yTip = if (expanded) h * 0.3f else h * 0.7f
            val path =
              androidx.compose.ui.graphics.Path().apply {
                moveTo(w * 0.15f, yEdge)
                lineTo(w * 0.5f, yTip)
                lineTo(w * 0.85f, yEdge)
              }
            drawPath(
              path = path,
              color = resolvedContentColor,
              style =
                androidx.compose.ui.graphics.drawscope.Stroke(
                  width = strokePx,
                  cap = androidx.compose.ui.graphics.StrokeCap.Round,
                  join = androidx.compose.ui.graphics.StrokeJoin.Round,
                ),
            )
          }
      )
    }
    val minInteractiveSize =
      if (cssSized || isCompactGhostPicker || resolvedPadding != null) {
        0.dp
      } else {
        androidx.compose.material3.LocalMinimumInteractiveComponentSize.current
      }
    CompositionLocalProvider(
      androidx.compose.material3.LocalMinimumInteractiveComponentSize provides minInteractiveSize
    ) {
      Box(modifier = layoutModifier, propagateMinConstraints = true) {
        val pickerEnabled = !isDisabled && !pointerEventsNone
        val pickerKeepColors = pointerEventsNone && !isDisabled
        when (variant) {
          ComponentVariant.COMPONENT_VARIANT_SECONDARY ->
            FilledTonalButton(
              onClick = { expanded = true },
              enabled = pickerEnabled,
              modifier = buttonModifier,
              shape = shape,
              colors =
                if (pickerKeepColors) {
                  ButtonDefaults.filledTonalButtonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                    disabledContainerColor = resolvedContainerColor,
                    disabledContentColor = resolvedContentColor,
                  )
                } else {
                  ButtonDefaults.filledTonalButtonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                  )
                },
              border = border,
              contentPadding = contentPadding,
              content = buttonContent,
            )
          ComponentVariant.COMPONENT_VARIANT_OUTLINE ->
            OutlinedButton(
              onClick = { expanded = true },
              enabled = pickerEnabled,
              modifier = buttonModifier,
              shape = shape,
              colors =
                if (pickerKeepColors) {
                  ButtonDefaults.outlinedButtonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                    disabledContainerColor = resolvedContainerColor,
                    disabledContentColor = resolvedContentColor,
                  )
                } else {
                  ButtonDefaults.outlinedButtonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                  )
                },
              border = border ?: ButtonDefaults.outlinedButtonBorder(enabled = !isDisabled),
              contentPadding = contentPadding,
              content = buttonContent,
            )
          ComponentVariant.COMPONENT_VARIANT_GHOST ->
            TextButton(
              onClick = { expanded = true },
              enabled = pickerEnabled,
              modifier = buttonModifier,
              shape = shape,
              colors =
                if (pickerKeepColors) {
                  ButtonDefaults.textButtonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                    disabledContainerColor = resolvedContainerColor,
                    disabledContentColor = resolvedContentColor,
                  )
                } else {
                  ButtonDefaults.textButtonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                  )
                },
              border = border,
              contentPadding = contentPadding,
              content = buttonContent,
            )
          else ->
            Button(
              onClick = { expanded = true },
              enabled = pickerEnabled,
              modifier = buttonModifier,
              shape = shape,
              colors =
                if (pickerKeepColors) {
                  ButtonDefaults.buttonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                    disabledContainerColor = resolvedContainerColor,
                    disabledContentColor = resolvedContentColor,
                  )
                } else {
                  ButtonDefaults.buttonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                  )
                },
              border = border,
              contentPadding = contentPadding,
              content = buttonContent,
            )
        }
        DropdownMenu(
          expanded = expanded,
          onDismissRequest = { expanded = false },
          shape = RoundedCornerShape(8.dp),
          containerColor = aetherColorScheme.surface,
          border = BorderStroke(1.dp, aetherColorScheme.outlineVariant),
        ) {
          var currentGroup: String? = null
          for (choice in options) {
            if (choice.group.isNotEmpty() && choice.group != currentGroup) {
              if (currentGroup != null) {
                HorizontalDivider(color = aetherColorScheme.outlineVariant)
              }
              currentGroup = choice.group
              DropdownMenuItem(
                text = {
                  Text(
                    text = choice.group,
                    fontWeight = FontWeight.Bold,
                    fontSize = 12.sp,
                    color = aetherColorScheme.onSurfaceVariant,
                  )
                },
                enabled = false,
                onClick = {},
              )
            } else if (choice.group.isEmpty() && currentGroup != null) {
              HorizontalDivider(color = aetherColorScheme.outlineVariant)
              currentGroup = null
            }
            DropdownMenuItem(
              text = { Text(choice.label, color = aetherColorScheme.onSurface) },
              enabled = !choice.disabled,
              colors =
                androidx.compose.material3.MenuDefaults.itemColors(
                  textColor = aetherColorScheme.onSurface,
                  disabledTextColor = aetherColorScheme.onSurfaceVariant,
                ),
              onClick = {
                val nextValue =
                  if (allowsMultiple) {
                    val currentSet =
                      selected
                        .split(",")
                        .map { it.trim() }
                        .filter { it.isNotEmpty() }
                        .toMutableSet()
                    if (!currentSet.add(choice.value)) {
                      currentSet.remove(choice.value)
                    }
                    currentSet.joinToString(",")
                  } else {
                    choice.value
                  }
                if (stateKey.isNotEmpty()) {
                  context.writeControlState(stateKey, nextValue)
                  onStateChanged?.invoke()
                } else {
                  localSelected = nextValue
                  node
                    .formFieldNameStr(vp)
                    .takeIf { it.isNotEmpty() }
                    ?.let { fieldKey ->
                      viewportState.registerFormField(node.owningFormId(vp), fieldKey, nextValue)
                    }
                }
                if (!allowsMultiple) {
                  expanded = false
                }
                val protoChangeAction =
                  node.findProtoAction(vp, "onChange", viewportState = context.viewportState)
                if (protoChangeAction == null) {
                  Log.w("Picker '$nodeId' has no onChange action to dispatch")
                }
                if (protoChangeAction != null) {
                  handleProtoAction(
                    action = protoChangeAction,
                    stateStore = context.stateStore,
                    scope = context.scope,
                    navigationListener = context.navigationListener,
                    layoutCache = context.layoutCache,
                    namespace = activeNamespace,
                    context = androidContext,
                    onStateChanged = onStateChanged,
                    engine = engine,
                    viewportState = context.viewportState,
                    currentPath = activePath,
                    actionKey = "${node.id(vp)}:onChange",
                    event = InteractionEvent.of("value" to choice.value),
                  )
                }
              },
            )
          }
        }
      }
    }
  }

  register("PICKER", dropdownBuilder)

  val segmentedControlBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    val rawStateKey =
      node.inputStateKeyStr(vp)
        ?: if (node.stateBindingsCount(vp) > 0) {
          node.typedStateBindings["value"]?.stateKey
            ?: node.typedStateBindings["selected"]?.stateKey
            ?: node.typedStateBindings["stateKey"]?.stateKey
            ?: node.typedStateBindings["state_key"]?.stateKey
        } else {
          null
        }
    val stateKey = resolveCleanStateKey(rawStateKey) ?: ""
    val isDisabled = node.disabledVal(vp)
    val pointerEventsNone = node.isPointerEventsNone(vp)
    val directOptions = node.selectOptionsList(vp)
    val options = directOptions.ifEmpty {
      val childCount = node.childCount(vp)
      if (childCount == 0) {
        emptyList()
      } else {
        val synthesized = ArrayList<TypedSelectOption>(childCount)
        for (i in 0 until childCount) {
          val child = node.child(vp, i)
          if (child.nodeTypeVal(vp) == ClientNodeType.FALLBACK) continue
          val lbl = child.textValueStr(vp) ?: ""
          if (lbl.isNotEmpty()) {
            synthesized.add(
              TypedSelectOption(
                label = lbl,
                value = lbl,
                disabled = child.disabledVal(vp),
                groupLabel = "",
              )
            )
          }
        }
        synthesized
      }
    }
    val defaultSelected =
      node.textValueStr(vp)
        ?: node.componentProp(vp, "selected")
        ?: node.componentProp(vp, "value")
        ?: ""
    val selected =
      if (stateKey.isNotEmpty()) {
        context.observeControlState(stateKey).value ?: defaultSelected
      } else {
        val fieldKey = node.formFieldNameStr(vp).takeIf { it.isNotEmpty() }
        fieldKey?.let { context.observeControlState(it).value } ?: defaultSelected
      }
    var localSelected by remember(node.id(vp), selected) { mutableStateOf(selected) }
    val activeSelected = if (stateKey.isNotEmpty()) selected else localSelected
    val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
    val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
    val androidContext = env?.androidContext ?: LocalContext.current
    val engine = if (env != null) env.engine else LocalEngine.current
    val activePath = env?.activePath ?: LocalActivePath.current
    val aetherColorScheme = env?.colorScheme ?: Theme.colorScheme
    val typedBg = node.backgroundColorVal(vp, context.viewportState, aetherColorScheme)
    val typedFg = node.textColorVal(vp, context.viewportState, aetherColorScheme)
    val resolvedFontSize =
      node.resolvedFontSizeSp(vp, context.viewportState)
        ?: androidx.compose.ui.unit.TextUnit.Unspecified
    // The native M3 segmented buttons with every color from the theme, in web's `.ae-segment`
    // roles: the selected segment in `surface` / text, the others in the group's background
    // (`surface-container`) / muted text, bordered in `outline`; disabled at M3's opacities. The
    // node's own background and color win for the unselected segments.
    val buttonColors =
      SegmentedButtonDefaults.colors(
        activeContainerColor = aetherColorScheme.surface,
        activeContentColor = aetherColorScheme.onSurface,
        activeBorderColor = aetherColorScheme.outline,
        inactiveContainerColor = typedBg ?: aetherColorScheme.surfaceContainer,
        inactiveContentColor = typedFg ?: aetherColorScheme.onSurfaceVariant,
        inactiveBorderColor = aetherColorScheme.outline,
        disabledActiveContainerColor = aetherColorScheme.surface,
        disabledActiveContentColor =
          if (pointerEventsNone && !isDisabled) aetherColorScheme.onSurface
          else aetherColorScheme.onSurface.copy(alpha = 0.38f),
        disabledActiveBorderColor =
          if (pointerEventsNone && !isDisabled) aetherColorScheme.outline
          else aetherColorScheme.outline.copy(alpha = 0.12f),
        disabledInactiveContainerColor = typedBg ?: aetherColorScheme.surfaceContainer,
        disabledInactiveContentColor =
          if (pointerEventsNone && !isDisabled) (typedFg ?: aetherColorScheme.onSurfaceVariant)
          else aetherColorScheme.onSurface.copy(alpha = 0.38f),
        disabledInactiveBorderColor =
          if (pointerEventsNone && !isDisabled) aetherColorScheme.outline
          else aetherColorScheme.outline.copy(alpha = 0.12f),
      )

    val cssSized = isControlCssSized(node, vp, context.viewportState)
    val minInteractiveSize =
      if (cssSized) 0.dp
      else androidx.compose.material3.LocalMinimumInteractiveComponentSize.current
    CompositionLocalProvider(
      androidx.compose.material3.LocalMinimumInteractiveComponentSize provides minInteractiveSize
    ) {
      SingleChoiceSegmentedButtonRow(modifier = layoutModifier) {
        options.forEachIndexed { index, choice ->
          val isSelected = activeSelected.isNotEmpty() && activeSelected == choice.value
          SegmentedButton(
            shape = SegmentedButtonDefaults.itemShape(index = index, count = options.size),
            colors = buttonColors,
            onClick = {
              localSelected = choice.value
              if (stateKey.isNotEmpty()) {
                context.writeControlState(stateKey, choice.value)
                onStateChanged?.invoke()
              } else {
                node
                  .formFieldNameStr(vp)
                  .takeIf { it.isNotEmpty() }
                  ?.let { fieldKey ->
                    context.viewportState.registerFormField(
                      node.owningFormId(vp),
                      fieldKey,
                      choice.value,
                    )
                  }
              }
              val protoChangeAction =
                node.findProtoAction(vp, "onChange", viewportState = context.viewportState)
              if (protoChangeAction != null) {
                handleProtoAction(
                  action = protoChangeAction,
                  stateStore = context.stateStore,
                  scope = context.scope,
                  navigationListener = context.navigationListener,
                  layoutCache = context.layoutCache,
                  namespace = activeNamespace,
                  context = androidContext,
                  onStateChanged = onStateChanged,
                  engine = engine,
                  viewportState = context.viewportState,
                  currentPath = activePath,
                  actionKey = "${node.id(vp)}:onChange",
                  event = InteractionEvent.of("value" to choice.value),
                )
              }
            },
            selected = isSelected,
            enabled = !isDisabled && !pointerEventsNone && !choice.disabled,
            // Web's segmented control has no checkmark: the selected segment is filled.
            icon = {},
            label = {
              Text(text = choice.label, fontSize = resolvedFontSize, maxLines = 1, softWrap = false)
            },
          )
        }
      }
    }
  }

  register("SEGMENTED_CONTROL", segmentedControlBuilder)

  val datePickerBuilder: ComposeComponentBuilder = { node, layoutModifier, context ->
    val env = context.leanEnv
    val vp = env?.vp ?: LocalViewportHandle.current
    val stateKey = node.inputStateKeyStr(vp) ?: ""
    val isDisabled = node.disabledVal(vp)
    val pointerEventsNone = node.isPointerEventsNone(vp)
    val staticDateVal = node.textValueStr(vp) ?: ""
    val observedFieldDate =
      if (stateKey.isEmpty()) {
        node
          .formFieldNameStr(vp)
          .takeIf { it.isNotEmpty() }
          ?.let { context.observeControlState(it).value }
      } else {
        null
      }
    var localDateVal by
      remember(node.id(vp), staticDateVal, observedFieldDate) { mutableStateOf<String?>(null) }
    val dateVal =
      if (stateKey.isNotEmpty()) {
        context.observeControlState(stateKey).value ?: staticDateVal
      } else {
        localDateVal ?: observedFieldDate ?: staticDateVal
      }
    // `min_value` / `max_value` carry the `iso_8601` arm for dates (web emits them verbatim
    // as `min`/`max` on `<input type=date>`, html.rs:3701-3740).
    val minMillis = parseIsoDateToMillis(node.minIsoBoundStr(vp))
    val maxMillis = parseIsoDateToMillis(node.maxIsoBoundStr(vp))
    val ctx = env?.androidContext ?: LocalContext.current
    val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
    val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
    val engine = if (env != null) env.engine else LocalEngine.current
    val activePath = env?.activePath ?: LocalActivePath.current
    val protoChangeAction =
      node.findProtoAction(vp, "onChange", viewportState = context.viewportState)

    val variant = node.variantVal(vp)
    val aetherColorScheme = env?.colorScheme ?: Theme.colorScheme
    val viewportState = context.viewportState
    val typedBg = node.backgroundColorVal(vp, viewportState, aetherColorScheme)
    val typedFg = node.textColorVal(vp, viewportState, aetherColorScheme)
    val typedBorder = node.borderVal(vp, viewportState, aetherColorScheme)
    val typedRadius = node.cornerRadiusDp(vp, viewportState)
    val resolvedPadding = node.paddingInsets(vp, viewportState)
    val explicitHeight = node.heightDp(vp, viewportState)
    val explicitMaxHeight = node.maxHeightDp(vp, viewportState)
    val cssSized =
      node.minHeightDp(vp, viewportState) != null ||
        explicitHeight != null ||
        explicitMaxHeight != null
    val isCompactCssHeight =
      (explicitHeight != null && explicitHeight <= 30.dp) ||
        (explicitMaxHeight != null && explicitMaxHeight <= 30.dp)
    val shape = typedRadius?.let { RoundedCornerShape(it) } ?: RoundedCornerShape(8.dp)
    val border =
      if (typedBorder != null && typedBorder.width > 0.dp)
        BorderStroke(typedBorder.width, typedBorder.color)
      else if (variant == ComponentVariant.COMPONENT_VARIANT_UNSPECIFIED)
        BorderStroke(1.dp, aetherColorScheme.outlineVariant)
      else null
    val contentPadding =
      when {
        resolvedPadding != null ->
          PaddingValues(
            start = resolvedPadding.left?.dp?.coerceAtLeast(0.dp) ?: 0.dp,
            top = resolvedPadding.top?.dp?.coerceAtLeast(0.dp) ?: 0.dp,
            end = resolvedPadding.right?.dp?.coerceAtLeast(0.dp) ?: 0.dp,
            bottom = resolvedPadding.bottom?.dp?.coerceAtLeast(0.dp) ?: 0.dp,
          )
        isCompactCssHeight -> PaddingValues(horizontal = 12.dp, vertical = 0.dp)
        else -> PaddingValues(horizontal = 12.dp, vertical = 8.dp)
      }
    val buttonModifier =
      when {
        cssSized -> Modifier.heightIn(min = 1.dp).widthIn(min = 1.dp)
        else -> Modifier
      }
    val resolvedContainerColor =
      typedBg
        ?: when (variant) {
          ComponentVariant.COMPONENT_VARIANT_PRIMARY -> aetherColorScheme.primary
          ComponentVariant.COMPONENT_VARIANT_SECONDARY -> aetherColorScheme.secondaryContainer
          ComponentVariant.COMPONENT_VARIANT_OUTLINE,
          ComponentVariant.COMPONENT_VARIANT_GHOST -> Color.Transparent
          ComponentVariant.COMPONENT_VARIANT_DESTRUCTIVE -> aetherColorScheme.error
          else -> aetherColorScheme.surface
        }
    val resolvedContentColor =
      typedFg
        ?: when (variant) {
          ComponentVariant.COMPONENT_VARIANT_PRIMARY -> aetherColorScheme.onPrimary
          ComponentVariant.COMPONENT_VARIANT_SECONDARY -> aetherColorScheme.onSecondaryContainer
          ComponentVariant.COMPONENT_VARIANT_OUTLINE,
          ComponentVariant.COMPONENT_VARIANT_GHOST -> aetherColorScheme.primary
          ComponentVariant.COMPONENT_VARIANT_DESTRUCTIVE -> aetherColorScheme.onError
          else -> aetherColorScheme.onSurface
        }
    val labelText =
      if (dateVal.isNotEmpty()) {
        dateVal
      } else {
        node.placeholderStr(vp)?.takeIf { it.isNotEmpty() } ?: "Select Date"
      }
    val fontSize = node.resolvedFontSizeSp(vp, viewportState) ?: 14.sp
    val openDialog: () -> Unit = {
      val calendar = java.util.Calendar.getInstance()
      // Open on the current value (a browser's date control does the same).
      parseIsoDateToMillis(dateVal)?.let { millis ->
        calendar.timeZone = java.util.TimeZone.getTimeZone("UTC")
        calendar.timeInMillis = millis
      }
      val dialog =
        android.app.DatePickerDialog(
          ctx,
          { _, year, month, dayOfMonth ->
            val calendarSelected = java.util.Calendar.getInstance()
            calendarSelected.set(year, month, dayOfMonth)
            val formattedDate = formatMillisToISO(calendarSelected.timeInMillis)
            if (stateKey.isNotEmpty()) {
              context.writeControlState(stateKey, formattedDate)
              onStateChanged?.invoke()
            } else {
              localDateVal = formattedDate
              node
                .formFieldNameStr(vp)
                .takeIf { it.isNotEmpty() }
                ?.let { fieldKey ->
                  context.viewportState.registerFormField(
                    node.owningFormId(vp),
                    fieldKey,
                    formattedDate,
                  )
                }
            }
            if (protoChangeAction != null) {
              handleProtoAction(
                action = protoChangeAction,
                stateStore = context.stateStore,
                scope = context.scope,
                navigationListener = context.navigationListener,
                layoutCache = context.layoutCache,
                namespace = activeNamespace,
                context = ctx,
                onStateChanged = onStateChanged,
                engine = engine,
                viewportState = context.viewportState,
                currentPath = activePath,
                actionKey = "${node.id(vp)}:onChange",
                event = InteractionEvent.of("value" to formattedDate),
              )
            }
          },
          calendar.get(java.util.Calendar.YEAR),
          calendar.get(java.util.Calendar.MONTH),
          calendar.get(java.util.Calendar.DAY_OF_MONTH),
        )
      // The platform picker clamps by epoch millis; M3's `SelectableDates` would be the
      // Compose-native equivalent if this widget ever moves off `DatePickerDialog`.
      if (minMillis != null) dialog.datePicker.minDate = minMillis
      if (maxMillis != null && (minMillis == null || maxMillis >= minMillis)) {
        dialog.datePicker.maxDate = maxMillis
      }
      dialog.show()
    }
    // reset.css `input { font-family: inherit; font-size: inherit; line-height: inherit }`
    // (resolved into the date picker's style by the core), plus its own weight / style /
    // letter-spacing.
    val buttonContent: @Composable androidx.compose.foundation.layout.RowScope.() -> Unit = {
      Text(
        text = labelText,
        fontSize = fontSize,
        fontWeight = node.resolvedFontWeight(vp),
        fontStyle = node.resolvedFontStyle(vp),
        fontFamily = node.resolvedFontFamily(vp),
        letterSpacing = node.letterSpacingSp(vp, viewportState) ?: TextUnit.Unspecified,
        lineHeight = node.lineHeightEm(vp, viewportState) ?: TextUnit.Unspecified,
      )
    }
    val minInteractiveSize =
      if (cssSized || resolvedPadding != null) {
        0.dp
      } else {
        androidx.compose.material3.LocalMinimumInteractiveComponentSize.current
      }
    CompositionLocalProvider(
      androidx.compose.material3.LocalMinimumInteractiveComponentSize provides minInteractiveSize
    ) {
      Box(modifier = layoutModifier, propagateMinConstraints = true) {
        val datePickerEnabled = !isDisabled && !pointerEventsNone
        val datePickerKeepColors = pointerEventsNone && !isDisabled
        when (variant) {
          ComponentVariant.COMPONENT_VARIANT_SECONDARY ->
            FilledTonalButton(
              onClick = openDialog,
              enabled = datePickerEnabled,
              modifier = buttonModifier,
              shape = shape,
              colors =
                if (datePickerKeepColors) {
                  ButtonDefaults.filledTonalButtonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                    disabledContainerColor = resolvedContainerColor,
                    disabledContentColor = resolvedContentColor,
                  )
                } else {
                  ButtonDefaults.filledTonalButtonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                  )
                },
              border = border,
              contentPadding = contentPadding,
              content = buttonContent,
            )
          ComponentVariant.COMPONENT_VARIANT_OUTLINE ->
            OutlinedButton(
              onClick = openDialog,
              enabled = datePickerEnabled,
              modifier = buttonModifier,
              shape = shape,
              colors =
                if (datePickerKeepColors) {
                  ButtonDefaults.outlinedButtonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                    disabledContainerColor = resolvedContainerColor,
                    disabledContentColor = resolvedContentColor,
                  )
                } else {
                  ButtonDefaults.outlinedButtonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                  )
                },
              border = border ?: ButtonDefaults.outlinedButtonBorder(enabled = !isDisabled),
              contentPadding = contentPadding,
              content = buttonContent,
            )
          ComponentVariant.COMPONENT_VARIANT_GHOST ->
            TextButton(
              onClick = openDialog,
              enabled = datePickerEnabled,
              modifier = buttonModifier,
              shape = shape,
              colors =
                if (datePickerKeepColors) {
                  ButtonDefaults.textButtonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                    disabledContainerColor = resolvedContainerColor,
                    disabledContentColor = resolvedContentColor,
                  )
                } else {
                  ButtonDefaults.textButtonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                  )
                },
              border = border,
              contentPadding = contentPadding,
              content = buttonContent,
            )
          else ->
            Button(
              onClick = openDialog,
              enabled = datePickerEnabled,
              modifier = buttonModifier,
              shape = shape,
              colors =
                if (datePickerKeepColors) {
                  ButtonDefaults.buttonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                    disabledContainerColor = resolvedContainerColor,
                    disabledContentColor = resolvedContentColor,
                  )
                } else {
                  ButtonDefaults.buttonColors(
                    containerColor = resolvedContainerColor,
                    contentColor = resolvedContentColor,
                  )
                },
              border = border,
              contentPadding = contentPadding,
              content = buttonContent,
            )
        }
      }
    }
  }

  register("DATE_PICKER", datePickerBuilder)
}

/**
 * A slider's authored bounds, 0 to 100 when unset: an inverted range is swapped and an empty one
 * widened by one, because Material refuses both. The iOS runtime's `sanitizeNumericRange`.
 */
internal fun sanitizeNumericRange(min: Float?, max: Float?): Pair<Float, Float> {
  val a = min?.takeIf { it.isFinite() } ?: 0f
  val b = max?.takeIf { it.isFinite() } ?: 100f
  val lo = minOf(a, b)
  val hi = maxOf(a, b)
  return lo to (if (hi > lo) hi else lo + 1f)
}

private fun isControlCssSized(node: UpbNode, vp: Long, viewportState: AetherHostState): Boolean {
  val flags = node.renderFlags(vp)
  if (
    (flags and
      (RENDER_FLAG_HAS_EXPLICIT_HEIGHT or
        RENDER_FLAG_HAS_MIN_MAX_HEIGHT or
        RENDER_FLAG_HAS_EXPLICIT_WIDTH or
        RENDER_FLAG_HAS_MIN_MAX_WIDTH)) != 0L
  ) {
    return true
  }
  return node.heightDp(vp, viewportState) != null ||
    node.minHeightDp(vp, viewportState) != null ||
    node.maxHeightDp(vp, viewportState) != null
}

/**
 * A checkbox's or switch's inline `label`. The web draws it as `<label><input/><span
 * class="ae-form-label">…</span></label>`: the `label` and `.ae-form-label` rules fix its family,
 * size (`--text-sm`), weight (500) and color (`--color-text`), and the rest (line-height,
 * letter-spacing, transform, style, decoration, shadow) is inherited, which the core resolves into
 * the control's own style (`inherit_mask`).
 */
@Composable
internal fun ControlLabelText(
  node: UpbNode,
  vp: Long,
  label: String,
  viewportState: AetherHostState,
) {
  val text =
    when (node.textTransformCode(vp)) {
      1 -> label.uppercase()
      2 -> label.lowercase()
      3 -> capitalizeWords(label)
      else -> label
    }
  Text(
    text = text,
    color = resolveThemeColor("var(--color-text, #000000)"),
    fontSize = resolveTokenKeyToDp("text-sm", viewportState)?.value?.sp ?: 14.sp,
    fontWeight = FontWeight.Medium,
    fontStyle = node.fontStyleVal(vp),
    letterSpacing = node.letterSpacingSp(vp, viewportState) ?: TextUnit.Unspecified,
    lineHeight = node.lineHeightEm(vp, viewportState) ?: TextUnit.Unspecified,
    textDecoration = node.textDecorationVal(vp),
    style =
      androidx.compose.ui.text.TextStyle(
        shadow = resolveComposeTextShadow(node.textShadowsList(vp, viewportState))
      ),
  )
}

/**
 * The ambient text style inside an Aether button: Material's `labelLarge` size and weight, the
 * fallbacks for a label the core resolved neither for, but none of the Material typography that CSS
 * has no counterpart for. `.ae-button` sets no `letter-spacing` (`normal`, so not `labelLarge`'s
 * 0.1sp) and its `line-height` inherits (the core resolves it into the node; not `labelLarge`'s
 * 20sp). The text nodes a button wraps read this style on the standard renderer, so it must agree
 * with what FastText (which ignores the ambient style) and the web draw.
 */
internal fun buttonContentTextStyle(
  outer: androidx.compose.ui.text.TextStyle,
  labelLarge: androidx.compose.ui.text.TextStyle,
): androidx.compose.ui.text.TextStyle =
  outer
    .merge(labelLarge)
    .copy(
      fontFamily = outer.fontFamily ?: Fonts.defaultFamilyFor(labelLarge.fontFamily),
      letterSpacing = outer.letterSpacing,
      lineHeight = outer.lineHeight,
      lineHeightStyle = outer.lineHeightStyle,
    )

/** Whether the button's style makes its children flex items (`display: flex` or a direction). */
private fun UpbNode.isFlexButton(vp: Long): Boolean {
  if (type(vp) == 0 || !isValid) return false
  val display = CssKeywords.of(CssKeywords.CSS_DISPLAY, layoutStyleDisplay(vp))
  return display == "flex" || display == "inline-flex" || directionStr(vp) != null
}

/**
 * The flex layout of a button's children: centered on both axes and 8dp apart unless the button's
 * style says otherwise, as web's `button` rule (client/web/runtime/src/aether-components.web.css).
 */
@Composable
private fun rememberButtonFlexPolicy(
  node: UpbNode,
  vp: Long,
  viewportState: AetherHostState,
  isRow: Boolean,
): FlexMeasurePolicy {
  val spacing = node.gapDp(vp, viewportState) ?: 8.dp
  val rowSpacing = node.rowGapDp(vp, viewportState)
  val columnSpacing = node.columnGapDp(vp, viewportState)
  val justifyContent = node.justifyContentStr(vp) ?: "center"
  val alignItems = node.alignItemsStr(vp) ?: "center"
  val isReverse = node.flexReverseVal(vp)
  return remember(
    isRow,
    spacing,
    rowSpacing,
    columnSpacing,
    justifyContent,
    alignItems,
    isReverse,
  ) {
    FlexMeasurePolicy(
      isHorizontal = isRow,
      isWrapped = false,
      spacing = spacing,
      rowSpacing = rowSpacing,
      columnSpacing = columnSpacing,
      gapFraction = null,
      justifyContent = justifyContent,
      alignItems = alignItems,
      isReverse = isReverse,
    )
  }
}

@Composable
@NonRestartableComposable
internal fun RenderButtonNode(
  node: UpbNode,
  vp: Long,
  renderFlags: Long,
  layoutModifier: Modifier,
  viewportState: AetherHostState,
  stateStore: StateStore,
  layoutCache: LayoutCache?,
  navigationListener: NavigationListener?,
  env: LeanRenderEnv? = null,
) {
  val lean = PerfFlags.leanComposeNode
  val scope = env?.coroutineScope ?: LocalViewportCoroutineScope.current ?: rememberCoroutineScope()
  val label = node.textValueStr(vp) ?: ""
  val activeNamespace = env?.activeNamespace ?: LocalActiveNamespace.current
  val onStateChanged = if (env != null) env.onStateChanged else LocalOnStateStoreChanged.current
  val androidContext = env?.androidContext ?: LocalContext.current
  val engine = if (env != null) env.engine else LocalEngine.current
  val activePath = env?.activePath ?: LocalActivePath.current
  // Web reads only the typed `disabled` here (html.rs:4003).
  val isDisabled = node.disabledVal(vp)
  val pointerEventsNone = node.isPointerEventsNone(vp, renderFlags)
  val buttonTypeCode = node.buttonType(vp)
  val hasClickActions = !lean || (renderFlags and RENDER_FLAG_HAS_ACTIONS) != 0L
  val nav =
    if (!lean || (renderFlags and RENDER_FLAG_HAS_TAP_OR_NAV) != 0L) {
      node.linkNavigationVal(vp)
    } else {
      null
    }
  val variant = node.variantVal(vp)
  // A typed size has no geometry of its own: the theme's `.ae-button-<size>` sizes the button
  // through the stylesheet, and without a theme it is the platform's own button.
  val hasTypedSize = node.sizeVal(vp) != ComponentSize.COMPONENT_SIZE_UNSPECIFIED
  val aetherColorScheme = env?.colorScheme ?: Theme.colorScheme
  val hasExplicitVariant = variant != ComponentVariant.COMPONENT_VARIANT_UNSPECIFIED
  val typedBg =
    if (!lean || (renderFlags and RENDER_FLAG_HAS_BACKGROUND_COLOR) != 0L) {
      node.backgroundColorVal(vp, viewportState, aetherColorScheme)
    } else {
      null
    }
  val typedFg =
    if (!lean || (renderFlags and RENDER_FLAG_TEXT_HAS_COLOR) != 0L) {
      node.textColorVal(vp, viewportState, aetherColorScheme)
    } else {
      null
    }
  val typedBorder =
    if (!lean || (renderFlags and RENDER_FLAG_STYLE_BORDER) != 0L) {
      node.borderVal(vp, viewportState, aetherColorScheme)
    } else {
      null
    }
  val typedRadius =
    if (!lean || (renderFlags and RENDER_FLAG_STYLE_RADIUS) != 0L) {
      node.cornerRadiusDp(vp, viewportState)
    } else {
      null
    }

  val interactionSource = remember { MutableInteractionSource() }
  val prefetchModifier: Modifier =
    if (!lean || (nav != null && (nav.prefetchesOnPress || nav.prefetchesInViewport))) {
      val prefetchCoordinator = env?.prefetchCoordinator ?: LocalPrefetchCoordinator.current
      var hasWarmed by remember(nav?.url) { mutableStateOf(false) }
      val warmRoute: () -> Unit = {
        if (nav != null && !hasWarmed) {
          hasWarmed = true
          if (prefetchCoordinator.claim(nav.url)) {
            scope.launch(Dispatchers.IO) {
              prefetchCoordinator.withSlot { RoutePrefetch.warm(nav.url, stateStore, layoutCache) }
            }
          }
        }
      }
      if (!lean || (nav != null && nav.prefetchesOnPress)) {
        val isPressed by interactionSource.collectIsPressedAsState()
        if (nav != null && nav.prefetchesOnPress) {
          LaunchedEffect(isPressed) { if (isPressed) warmRoute() }
        }
      }
      if (nav != null && nav.prefetchesInViewport) {
        Modifier.onGloballyPositioned { coords ->
          if (!coords.isAttached || hasWarmed) return@onGloballyPositioned
          val visible = coords.boundsInWindow()
          if (visible.width > 0f && visible.height > 0f) warmRoute()
        }
      } else {
        Modifier
      }
    } else {
      Modifier
    }

  // The form a submit / reset acts on: explicit `form_id` / `form` prop, else the nearest
  // `<form>` ancestor (not only the direct parent, so a button inside a row inside the form
  // still finds it), else the implicit default form. Same resolution as iOS and web.
  val eagerTargetFormId = if (lean) null else node.owningFormId(vp)

  // Shared with the flat host view (FlatNodeActions.click).
  val onClick: () -> Unit = {
    performButtonClick(
      node = node,
      vp = vp,
      buttonTypeCode = buttonTypeCode,
      eagerTargetFormId = eagerTargetFormId,
      hasClickActions = hasClickActions,
      nav = nav,
      stateStore = stateStore,
      viewportState = viewportState,
      scope = scope,
      navigationListener = navigationListener,
      layoutCache = layoutCache,
      namespace = activeNamespace,
      context = androidContext,
      onStateChanged = onStateChanged,
      engine = engine,
      currentPath = activePath,
    )
  }

  val childCount = node.childCount(vp)
  val isSingleGlyphGhostButton =
    childCount == 0 &&
      variant == ComponentVariant.COMPONENT_VARIANT_GHOST &&
      hasTypedSize &&
      label.isNotEmpty() &&
      label.codePointCount(0, label.length) == 1
  val isCompactIconButton =
    isSingleGlyphGhostButton ||
      (label.isEmpty() &&
        childCount > 0 &&
        hasTypedSize &&
        (0 until childCount).all { node.child(vp, it).nodeTypeVal(vp) == ClientNodeType.SVG })
  val shape =
    when {
      typedRadius != null -> RoundedCornerShape(typedRadius)
      isCompactIconButton -> RoundedCornerShape(6.dp)
      else -> ButtonDefaults.shape
    }
  val border =
    if (typedBorder != null && typedBorder.width > 0.dp)
      BorderStroke(typedBorder.width, typedBorder.color)
    else null
  val effectiveLayoutDirection =
    if ((renderFlags and RENDER_FLAG_HAS_SEMANTICS_EXTRAS) != 0L) {
      node.layoutDirectionVal(vp)
        ?: env?.layoutDirection
        ?: androidx.compose.ui.platform.LocalLayoutDirection.current
    } else {
      env?.layoutDirection ?: androidx.compose.ui.platform.LocalLayoutDirection.current
    }
  val cssPadding =
    if (!lean || (renderFlags and RENDER_FLAG_STYLE_PADDING) != 0L) {
      node.paddingInsets(vp, viewportState, renderFlags)
    } else {
      null
    }
  val resolvedPadding =
    if (cssPadding != null) {
      node.paddingWithBorder(vp, viewportState, renderFlags, cssPadding, effectiveLayoutDirection)
    } else {
      null
    }
  // A button the stylesheet sizes (`button` is 40px tall; a chip resets to `height: auto;
  // min-height: 0`) is that size.
  val explicitHeight = node.heightDp(vp, viewportState)
  val explicitMaxHeight = node.maxHeightDp(vp, viewportState)
  val cssSized =
    node.minHeightDp(vp, viewportState) != null ||
      explicitHeight != null ||
      explicitMaxHeight != null
  val isCompactCssHeight =
    (explicitHeight != null && explicitHeight <= 30.dp) ||
      (explicitMaxHeight != null && explicitMaxHeight <= 30.dp)
  val contentPadding =
    when {
      isCompactIconButton && resolvedPadding == null -> PaddingValues(0.dp)
      resolvedPadding != null ->
        PaddingValues(
          start = resolvedPadding.left?.dp?.coerceAtLeast(0.dp) ?: 0.dp,
          top = resolvedPadding.top?.dp?.coerceAtLeast(0.dp) ?: 0.dp,
          end = resolvedPadding.right?.dp?.coerceAtLeast(0.dp) ?: 0.dp,
          bottom = resolvedPadding.bottom?.dp?.coerceAtLeast(0.dp) ?: 0.dp,
        )
      isCompactCssHeight -> PaddingValues(horizontal = 16.dp, vertical = 0.dp)
      else -> ButtonDefaults.ContentPadding
    }
  // A CSS-sized button is its CSS size: Material's own 40 x 58dp minimum (`defaultMinSize` inside
  // `Button`) must not override it. `defaultMinSize` only applies to a zero incoming minimum (its
  // documented contract), so a 1dp minimum on the way in turns it off; `defaultMinSize(0, 0)`
  // here
  // would leave the incoming minimum at zero and change nothing. This applies to every
  // stylesheet-styled button, not only chips: like web (`button` is `inline-flex`), a short label
  // ("OK", "+") is its content width rather than 58dp. The 48dp touch target is unaffected: M3's
  // clickable `Surface` still applies `minimumInteractiveComponentSize`.
  val compactSquareSize = 32.dp
  val sizedModifier =
    (when {
        isCompactIconButton && !cssSized ->
          layoutModifier.size(compactSquareSize).heightIn(min = 1.dp).widthIn(min = 1.dp)
        else -> layoutModifier
      })
      .then(if (cssSized) Modifier.heightIn(min = 1.dp).widthIn(min = 1.dp) else Modifier)
      .then(prefetchModifier)
  // The role colors of `.ae-button-<variant>` (aether-components.css), as web and the flat
  // painter: the app's `--button-<variant>-<slot>` token when it defines one, else the semantic
  // default: secondary in `--color-surface-container` / `--color-text` with a `--color-border`
  // stroke, ghost labels in `--color-text`.
  val roleVariant =
    when (variant) {
      ComponentVariant.COMPONENT_VARIANT_PRIMARY -> "primary"
      ComponentVariant.COMPONENT_VARIANT_SECONDARY -> "secondary"
      ComponentVariant.COMPONENT_VARIANT_OUTLINE -> "outline"
      ComponentVariant.COMPONENT_VARIANT_GHOST -> "ghost"
      ComponentVariant.COMPONENT_VARIANT_DESTRUCTIVE -> "danger"
      else -> null
    }
  val roleBorderColor = aetherColorScheme.buttonRole(roleVariant, "border")
  val resolvedContainerColor =
    typedBg
      ?: aetherColorScheme.buttonRole(roleVariant, "bg")
      ?: when (variant) {
        ComponentVariant.COMPONENT_VARIANT_PRIMARY -> aetherColorScheme.primary
        ComponentVariant.COMPONENT_VARIANT_SECONDARY -> aetherColorScheme.surfaceContainer
        ComponentVariant.COMPONENT_VARIANT_OUTLINE,
        ComponentVariant.COMPONENT_VARIANT_GHOST -> Color.Transparent
        ComponentVariant.COMPONENT_VARIANT_DESTRUCTIVE -> aetherColorScheme.error
        // UNSPECIFIED: the theme's primary, as web's base `.ae-button` and the flat painter.
        else -> aetherColorScheme.primary
      }
  val resolvedContentColor =
    typedFg
      ?: aetherColorScheme.buttonRole(roleVariant, "fg")
      ?: when (variant) {
        ComponentVariant.COMPONENT_VARIANT_PRIMARY -> aetherColorScheme.onPrimary
        ComponentVariant.COMPONENT_VARIANT_SECONDARY -> aetherColorScheme.text
        ComponentVariant.COMPONENT_VARIANT_OUTLINE ->
          if (isCompactIconButton) aetherColorScheme.onSurfaceVariant else aetherColorScheme.primary
        ComponentVariant.COMPONENT_VARIANT_GHOST ->
          if (isCompactIconButton) aetherColorScheme.onSurfaceVariant else aetherColorScheme.text
        ComponentVariant.COMPONENT_VARIANT_DESTRUCTIVE -> aetherColorScheme.onError
        else -> aetherColorScheme.onPrimary
      }
  // `ButtonDefaults`' disabled container, in the theme's `onSurface` (the flat painter's too).
  val disabledContainerColor = aetherColorScheme.onSurface.copy(alpha = 0.12f)
  val propagateChildTextColor = hasExplicitVariant || typedFg != null
  // Web's `button` is a centered flex row; an authored `display: flex` / `flex-direction` makes its
  // children flex items with the button's own direction, gap and alignment.
  val laysOutFlex = childCount > 0 && node.isFlexButton(vp)
  val isRow = laysOutFlex && node.directionStr(vp) != "vertical"
  fun childModifier(child: UpbNode): Modifier =
    if (laysOutFlex) {
      buildStackChildFlexModifier(child, vp, child.renderFlags(vp), isRow, lean, viewportState)
    } else {
      Modifier
    }
  val content: @Composable () -> Unit = {
    if (childCount > 0) {
      if (propagateChildTextColor) {
        val buttonInteractionColor = InteractionTextColor(node.id(vp), resolvedContentColor)
        if (env != null) {
          val prevInteractionTextColor = env.interactionTextColor
          if (prevInteractionTextColor == null) {
            env.interactionTextColor = buttonInteractionColor
          }
          node.forEachChild(vp) { child ->
            RenderComposeNodeSingleLean(
              node = child,
              viewportState = viewportState,
              stateStore = stateStore,
              modifier = childModifier(child),
              parentHandle = node.handle,
              layoutCache = layoutCache,
              navigationListener = navigationListener,
              env = env,
            )
          }
          env.interactionTextColor = prevInteractionTextColor
        } else if (LocalInteractionTextColor.current == null) {
          CompositionLocalProvider(LocalInteractionTextColor provides buttonInteractionColor) {
            node.forEachChild(vp) { child ->
              RenderComposeNodeSingleLean(
                node = child,
                viewportState = viewportState,
                stateStore = stateStore,
                modifier = childModifier(child),
                parentHandle = node.handle,
                layoutCache = layoutCache,
                navigationListener = navigationListener,
                env = null,
              )
            }
          }
        } else {
          node.forEachChild(vp) { child ->
            RenderComposeNodeSingleLean(
              node = child,
              viewportState = viewportState,
              stateStore = stateStore,
              modifier = childModifier(child),
              parentHandle = node.handle,
              layoutCache = layoutCache,
              navigationListener = navigationListener,
              env = null,
            )
          }
        }
      } else {
        node.forEachChild(vp) { child ->
          RenderComposeNodeSingleLean(
            node = child,
            viewportState = viewportState,
            stateStore = stateStore,
            modifier = childModifier(child),
            parentHandle = node.handle,
            layoutCache = layoutCache,
            navigationListener = navigationListener,
            env = env,
          )
        }
      }
    } else if (label.isNotEmpty()) {
      // `button { white-space: nowrap }` on the web: the label stays on one line unless the
      // button's own style lets it wrap.
      val labelModifier =
        when (node.layoutStyleTextStyleWhiteSpace(vp)) {
          0,
          2,
          3 -> Modifier.then(NoWrapTextElement)
          else -> Modifier
        }
      // The button's own line-height, or its ancestors' (reset.css `button { line-height:
      // inherit }`), which the core resolves into the button's style.
      val labelLineHeight =
        if (!lean || (renderFlags and RENDER_FLAG_TEXT_HAS_LINE_HEIGHT_OR_ALIGN) != 0L) {
          node.lineHeightEm(vp, viewportState) ?: TextUnit.Unspecified
        } else {
          TextUnit.Unspecified
        }
      // Typed text_style wins over the size preset (`.ae-button-{xs..xl}` font-size).
      val hasSemanticsExtras = (renderFlags and RENDER_FLAG_HAS_SEMANTICS_EXTRAS) != 0L
      val explicitLocaleList =
        if (!lean || hasSemanticsExtras || (renderFlags and RENDER_FLAG_TEXT_HAS_EXTRAS) != 0L)
          node.localeListVal(vp)
        else null
      val effectiveLocaleList =
        explicitLocaleList ?: (env?.aetherLocaleList ?: LocalAetherLocaleList.current)
      val effectiveTextDirection =
        when {
          hasSemanticsExtras && node.isAutoLayoutDirectionVal(vp) ->
            androidx.compose.ui.text.style.TextDirection.Content
          hasSemanticsExtras && node.layoutDirectionVal(vp) != null -> null
          env != null -> env.aetherTextDirection
          else -> LocalAetherTextDirection.current
        }
      val baseButtonTextStyle = androidx.compose.material3.LocalTextStyle.current
      val effectiveButtonTextStyle =
        if (effectiveLocaleList != null || effectiveTextDirection != null) {
          baseButtonTextStyle.merge(
            androidx.compose.ui.text.TextStyle(
              localeList = effectiveLocaleList,
              textDirection =
                effectiveTextDirection ?: androidx.compose.ui.text.style.TextDirection.Unspecified,
            )
          )
        } else {
          baseButtonTextStyle
        }
      val fallbackFontSize =
        if (isSingleGlyphGhostButton) 18.sp else androidx.compose.ui.unit.TextUnit.Unspecified
      if (
        lean &&
          (renderFlags and
            (RENDER_FLAG_TEXT_HAS_FONT_SIZE or
              RENDER_FLAG_TEXT_HAS_FONT_WEIGHT or
              RENDER_FLAG_TEXT_HAS_EXTRAS)) == 0L
      ) {
        val resolvedLineHeight = resolveCssLineHeight(fallbackFontSize, labelLineHeight)
        Text(
          text = label,
          modifier = labelModifier,
          fontSize = fallbackFontSize,
          fontFamily = Fonts.defaultFamilyFor(null),
          lineHeight = resolvedLineHeight,
          maxLines = if (isCompactIconButton) 1 else Int.MAX_VALUE,
          softWrap = !isCompactIconButton,
          style =
            effectiveButtonTextStyle.withCssShortLineBox(
              fallbackFontSize,
              resolvedLineHeight,
              fontFamily = Fonts.defaultFamilyFor(null),
              fontWeight = null,
            ),
        )
      } else {
        val hasFontSize = !lean || (renderFlags and RENDER_FLAG_TEXT_HAS_FONT_SIZE) != 0L
        val hasFontWeight = !lean || (renderFlags and RENDER_FLAG_TEXT_HAS_FONT_WEIGHT) != 0L
        val hasExtras = !lean || (renderFlags and RENDER_FLAG_TEXT_HAS_EXTRAS) != 0L
        val labelFontSize =
          (if (hasFontSize) node.resolvedFontSizeSp(vp, viewportState) else null)
            ?: fallbackFontSize
        val labelFontWeight = if (hasFontWeight) node.resolvedFontWeight(vp) else null
        val labelFontFamily =
          Fonts.defaultFamilyFor(if (hasExtras) node.resolvedFontFamily(vp) else null)
        val resolvedLineHeight = resolveCssLineHeight(labelFontSize, labelLineHeight)
        Text(
          text = label,
          modifier = labelModifier,
          fontSize = labelFontSize,
          fontWeight = labelFontWeight,
          fontStyle = if (hasExtras) node.resolvedFontStyle(vp) else null,
          fontFamily = labelFontFamily,
          textDecoration = if (hasExtras) node.resolvedTextDecoration(vp) else null,
          letterSpacing =
            (if (hasExtras) node.letterSpacingSp(vp, viewportState) else null)
              ?: androidx.compose.ui.unit.TextUnit.Unspecified,
          lineHeight = resolvedLineHeight,
          maxLines = if (isCompactIconButton) 1 else Int.MAX_VALUE,
          softWrap = !isCompactIconButton,
          style =
            effectiveButtonTextStyle.withCssShortLineBox(
              labelFontSize,
              resolvedLineHeight,
              labelFontFamily,
              labelFontWeight,
            ),
        )
      }
    }
  }

  // Variant -> M3 counterpart of `.ae-button-{primary,secondary,outline,ghost,danger}`
  // (core/styles/aether-components.css). Typed colours override the variant palette.
  val effectiveBorder =
    if (
      variant == ComponentVariant.COMPONENT_VARIANT_OUTLINE ||
        variant == ComponentVariant.COMPONENT_VARIANT_SECONDARY
    ) {
      // `.ae-button-outline` / `.ae-button-secondary`: 1px solid
      // var(--button-<variant>-border, var(--color-border)).
      border ?: BorderStroke(1.dp, roleBorderColor ?: aetherColorScheme.border)
    } else {
      // The other variants' stroke is transparent unless the app gives the role one.
      border ?: roleBorderColor?.let { BorderStroke(1.dp, it) }
    }
  val effectiveContainerColor =
    if (!isDisabled) {
      resolvedContainerColor
    } else {
      when (variant) {
        ComponentVariant.COMPONENT_VARIANT_OUTLINE,
        ComponentVariant.COMPONENT_VARIANT_GHOST -> Color.Transparent
        else -> disabledContainerColor
      }
    }
  val effectiveContentColor =
    if (!isDisabled) {
      resolvedContentColor
    } else {
      aetherColorScheme.onSurface.copy(alpha = 0.38f)
    }
  val rowMinSizeModifier =
    if (!cssSized && !isCompactIconButton) {
      Modifier.defaultMinSize(
        minWidth = ButtonDefaults.MinWidth,
        minHeight = ButtonDefaults.MinHeight,
      )
    } else {
      Modifier
    }
  val minInteractiveSize =
    if (cssSized || isCompactIconButton || resolvedPadding != null) {
      0.dp
    } else {
      androidx.compose.material3.LocalMinimumInteractiveComponentSize.current
    }
  val buttonContent: @Composable () -> Unit = {
    CompositionLocalProvider(
      androidx.compose.material3.LocalContentColor provides effectiveContentColor,
      androidx.compose.material3.LocalTextStyle provides
        buttonContentTextStyle(
          androidx.compose.material3.LocalTextStyle.current,
          androidx.compose.material3.MaterialTheme.typography.labelLarge,
        ),
    ) {
      val contentModifier = rowMinSizeModifier.padding(contentPadding)
      if (laysOutFlex) {
        Layout(
          content = content,
          modifier = contentModifier,
          measurePolicy = rememberButtonFlexPolicy(node, vp, viewportState, isRow),
        )
      } else {
        Row(
          modifier = contentModifier,
          horizontalArrangement = androidx.compose.foundation.layout.Arrangement.Center,
          verticalAlignment = Alignment.CenterVertically,
        ) {
          content()
        }
      }
    }
  }
  CompositionLocalProvider(
    androidx.compose.material3.LocalMinimumInteractiveComponentSize provides minInteractiveSize
  ) {
    if (pointerEventsNone) {
      androidx.compose.material3.Surface(
        modifier = sizedModifier.semantics { role = Role.Button },
        shape = shape,
        color = effectiveContainerColor,
        contentColor = effectiveContentColor,
        border = effectiveBorder,
        content = buttonContent,
      )
    } else {
      androidx.compose.material3.Surface(
        onClick = onClick,
        modifier = sizedModifier.semantics { role = Role.Button },
        enabled = !isDisabled,
        shape = shape,
        color = effectiveContainerColor,
        contentColor = effectiveContentColor,
        border = effectiveBorder,
        interactionSource = interactionSource,
        content = buttonContent,
      )
    }
  }
}

/**
 * `input_type` -> soft keyboard. Mirrors web's enum -> HTML `type` table (html.rs:1069-1086): PHONE
 * is `tel`, URL is `url`, PASSWORD is `password`. DATE/TIME/DATE_TIME are rendered by the
 * DatePicker path when possible; when they land here (TIME has no picker yet) they get a numeric
 * keyboard. COLOR and FILE have no Android text-entry equivalent and fall back to plain text.
 */
internal fun keyboardTypeForInput(kind: InputType): KeyboardType =
  when (kind) {
    InputType.INPUT_TYPE_EMAIL -> KeyboardType.Email
    InputType.INPUT_TYPE_NUMBER -> KeyboardType.Number
    InputType.INPUT_TYPE_PHONE -> KeyboardType.Phone
    InputType.INPUT_TYPE_URL -> KeyboardType.Uri
    InputType.INPUT_TYPE_PASSWORD -> KeyboardType.Password
    InputType.INPUT_TYPE_DATE,
    InputType.INPUT_TYPE_TIME,
    InputType.INPUT_TYPE_DATE_TIME -> KeyboardType.Number
    InputType.INPUT_TYPE_COLOR -> KeyboardType.Text
    else -> KeyboardType.Text
  }

/** `text_capitalization` -> IME capitalization (web `autocapitalize`, html.rs:1099-1108). */
internal fun keyboardCapitalizationFor(cap: TextCapitalization): KeyboardCapitalization =
  when (cap) {
    TextCapitalization.TEXT_CAPITALIZATION_NONE -> KeyboardCapitalization.None
    TextCapitalization.TEXT_CAPITALIZATION_SENTENCES -> KeyboardCapitalization.Sentences
    TextCapitalization.TEXT_CAPITALIZATION_WORDS -> KeyboardCapitalization.Words
    TextCapitalization.TEXT_CAPITALIZATION_CHARACTERS -> KeyboardCapitalization.Characters
    else -> KeyboardCapitalization.Unspecified
  }

private val autofillContentTypeKey: SemanticsPropertyKey<Any>? by lazy {
  runCatching {
      @Suppress("UNCHECKED_CAST")
      SemanticsProperties::class.java.getMethod("getContentType").invoke(SemanticsProperties)
        as? SemanticsPropertyKey<Any>
    }
    .getOrNull()
}

private val autofillContentTypeCompanion: Pair<Class<*>, Any>? by lazy {
  runCatching {
      val cls = Class.forName("androidx.compose.ui.autofill.ContentType")
      val companion = cls.getField("Companion").get(null) ?: return@runCatching null
      companion.javaClass to companion
    }
    .getOrNull()
}

private fun SemanticsPropertyReceiver.setAutofillContentType(autofillType: Any) {
  val key = autofillContentTypeKey ?: return
  this[key] = autofillType
}

/**
 * HTML `autocomplete` token (`autofill_hint`) -> Compose autofill `ContentType`. Unknown tokens
 * (e.g. `on`, `off`, `one-time-code` variants we don't map) return null and leave autofill to the
 * platform heuristics, which is what a browser does for unrecognised tokens too.
 */
internal fun autofillContentTypeForHint(hint: String?): Any? {
  if (hint.isNullOrBlank()) return null
  // Tokens may be space-separated ("section-blue shipping street-address"); the field-name
  // token is always last.
  val getterName =
    when (hint.trim().split(' ').last().lowercase()) {
      "username" -> "getUsername"
      "new-username" -> "getNewUsername"
      "password",
      "current-password" -> "getPassword"
      "new-password" -> "getNewPassword"
      "email" -> "getEmailAddress"
      "tel",
      "tel-national" -> "getPhoneNumber"
      "tel-country-code" -> "getPhoneCountryCode"
      "name" -> "getPersonFullName"
      "given-name" -> "getPersonFirstName"
      "family-name" -> "getPersonLastName"
      "additional-name" -> "getPersonMiddleName"
      "street-address" -> "getPostalAddress"
      "address-line1" -> "getAddressStreet"
      "address-level1" -> "getAddressRegion"
      "address-level2" -> "getAddressLocality"
      "country",
      "country-name" -> "getAddressCountry"
      "postal-code" -> "getPostalCode"
      "cc-number" -> "getCreditCardNumber"
      "cc-csc" -> "getCreditCardSecurityCode"
      "cc-exp" -> "getCreditCardExpirationDate"
      "cc-exp-month" -> "getCreditCardExpirationMonth"
      "cc-exp-year" -> "getCreditCardExpirationYear"
      "bday" -> "getBirthDateFull"
      "bday-day" -> "getBirthDateDay"
      "bday-month" -> "getBirthDateMonth"
      "bday-year" -> "getBirthDateYear"
      "sex" -> "getGender"
      "one-time-code" -> "getSmsOtpCode"
      else -> return null
    }
  val (companionClass, companionInstance) = autofillContentTypeCompanion ?: return null
  return runCatching { companionClass.getMethod(getterName).invoke(companionInstance) }.getOrNull()
}

private fun formatMillisToISO(millis: Long): String {
  val sdf = java.text.SimpleDateFormat("yyyy-MM-dd", java.util.Locale.US)
  sdf.timeZone = java.util.TimeZone.getTimeZone("UTC")
  return sdf.format(java.util.Date(millis))
}

/**
 * Parses the leading `yyyy-MM-dd` of an ISO-8601 string (the `ValueBound.iso_8601` arm used by
 * DATE_PICKER `min_value`/`max_value`; a `datetime-local` value like `2026-01-31T10:00` also works
 * because only the date part is consulted). Returns null for anything unparsable.
 */
internal fun parseIsoDateToMillis(iso: String?): Long? {
  if (iso.isNullOrBlank() || iso.length < 10) return null
  return try {
    val sdf = java.text.SimpleDateFormat("yyyy-MM-dd", java.util.Locale.US)
    sdf.timeZone = java.util.TimeZone.getTimeZone("UTC")
    sdf.isLenient = false
    sdf.parse(iso.substring(0, 10))?.time
  } catch (e: Exception) {
    // Runs whenever a DATE_PICKER composes, and `ParseException` quotes the server-authored
    // bound back in its message, so `v`. The bound is simply not applied.
    Log.v { "Unparsable ISO date bound: ${e.message}" }
    null
  }
}

/** A spinner's ring diameter per `size` (React Native's `small` 20 / `large` 36). */
internal fun spinnerDiameter(size: ComponentSize): Dp =
  when (size) {
    ComponentSize.COMPONENT_SIZE_XS -> 16.dp
    ComponentSize.COMPONENT_SIZE_SM -> 20.dp
    ComponentSize.COMPONENT_SIZE_LG -> 36.dp
    ComponentSize.COMPONENT_SIZE_XL -> 48.dp
    else -> 28.dp
  }

/**
 * A flat bar like web's `<progress>` / `<meter>`: no gap between indicator and track and no stop
 * dot at the track's end (M3's defaults). Indeterminate when [fraction] is null.
 */
@Composable
internal fun LinearProgress(fraction: Float?, modifier: Modifier, color: Color, trackColor: Color) {
  if (fraction != null) {
    LinearProgressIndicator(
      progress = { fraction },
      modifier = modifier,
      color = color,
      trackColor = trackColor,
      gapSize = 0.dp,
      drawStopIndicator = {},
    )
  } else {
    LinearProgressIndicator(
      modifier = modifier,
      color = color,
      trackColor = trackColor,
      gapSize = 0.dp,
    )
  }
}
