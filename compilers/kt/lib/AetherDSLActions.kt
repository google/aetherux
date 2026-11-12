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

// Strongly-typed actions and the `Aether`, `Clipboard` and `Camera` APIs.

// =========================================================================
// STRONGLY-TYPED ACTIONS (Zero JS Strings)
// =========================================================================

sealed class AetherAction {
  var debounceMs: Int = 0
  var throttleMs: Int = 0

  fun debounce(ms: Int): AetherAction {
    this.debounceMs = ms
    return this
  }

  fun throttle(ms: Int): AetherAction {
    this.throttleMs = ms
    return this
  }

  abstract fun toProtoCommand(): Command
}

fun debounce(ms: Int, action: AetherAction): AetherAction = action.debounce(ms)

fun throttle(ms: Int, action: AetherAction): AetherAction = action.throttle(ms)

class CommandAction(val command: Command) : AetherAction() {
  override fun toProtoCommand(): Command = command
}

fun preventDefault(): AetherAction = CommandAction(Command.getDefaultInstance())

fun stopPropagation(): AetherAction = CommandAction(Command.getDefaultInstance())

fun action(block: () -> Unit): AetherAction = CommandAction(Command.getDefaultInstance())

fun action(action: AetherAction): AetherAction = action

class UpdateStateAction(val key: String, val expression: AetherExpression) : AetherAction() {
  override fun toProtoCommand(): Command {
    val cmd = Command.newBuilder()
    val exprStr = expression.serializeForLegacy()
    val isToggle = exprStr == "!$key" || exprStr == "!($key)" || exprStr == "!state.$key"

    if (isToggle) {
      cmd.setType(CommandType.COMMAND_TYPE_TOGGLE_STATE)
      cmd.setToggleStateParams(ToggleStateParams.newBuilder().setKey(key))
    } else if (expression is ConstantValue) {
      cmd.setType(CommandType.COMMAND_TYPE_SET_STATE)
      cmd.setSetStateParams(SetStateParams.newBuilder().setKey(key).setValue(expression.literal))
    } else {
      cmd.setType(CommandType.COMMAND_TYPE_SET_STATE)
      cmd.setSetStateParams(
        SetStateParams.newBuilder().setKey(key).setValueExpr(expression.toProtoAST())
      )
    }
    return cmd.build()
  }
}

class NavigateAction(
  val route: String,
  val prefetch: String? = null,
  val replace: Boolean = false,
  val transition: String? = null,
  val routeExpr: AetherExpression? = null,
) : AetherAction() {
  constructor(
    routeExpr: AetherExpression,
    prefetch: String? = null,
    replace: Boolean = false,
    transition: String? = null,
  ) : this("", prefetch, replace, transition, routeExpr)

  override fun toProtoCommand(): Command {
    val cmd = Command.newBuilder().setType(CommandType.COMMAND_TYPE_NAVIGATE)
    val navBuilder = NavigateParams.newBuilder()
    if (routeExpr != null && routeExpr.isDynamic) {
      navBuilder.setScreenIdExpr(routeExpr.toProtoAST())
    } else {
      navBuilder.setScreenId(route)
    }
    if (prefetch != null) {
      // Exact and case-sensitive: an unrecognized mode leaves the field unset
      // rather than falling back to a `params` entry, which no reader consults.
      //
      // The alias set must stay identical to the JSX compiler's and to
      // AetherFirExtractor.kt's, or the same source spelling would mean
      // different things depending on which front end compiled it. `intent`
      // and `render` are Remix spellings, bare/`true` is Next.js, `eager` is
      // the HTML attribute value and our own older name for viewport.
      val strategy =
        when (prefetch) {
          "none",
          "false" -> PrefetchStrategy.PREFETCH_STRATEGY_NONE
          "hover",
          "intent" -> PrefetchStrategy.PREFETCH_STRATEGY_HOVER
          "viewport",
          "eager",
          "render",
          "true",
          "" -> PrefetchStrategy.PREFETCH_STRATEGY_VIEWPORT
          else -> PrefetchStrategy.PREFETCH_STRATEGY_UNSPECIFIED
        }

      if (strategy != PrefetchStrategy.PREFETCH_STRATEGY_UNSPECIFIED) {
        navBuilder.setPrefetchStrategy(strategy)
      }
    }
    // `replace` has always been a typed field on NavigateParams. This used to
    // write `params["replace"]` instead, which nothing reads, so every
    // `navigate(route, replace = true)` authored here was silently dropped.
    navBuilder.setReplace(replace)
    if (transition != null) {
      val screenTransition =
        when (transition) {
          "fade" -> ScreenTransition.SCREEN_TRANSITION_FADE
          "slide-left" -> ScreenTransition.SCREEN_TRANSITION_SLIDE_LEFT
          "slide-right" -> ScreenTransition.SCREEN_TRANSITION_SLIDE_RIGHT
          "zoom" -> ScreenTransition.SCREEN_TRANSITION_ZOOM
          "none" -> ScreenTransition.SCREEN_TRANSITION_NONE
          else -> ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED
        }
      if (screenTransition != ScreenTransition.SCREEN_TRANSITION_UNSPECIFIED) {
        navBuilder.setTransition(screenTransition)
      }
    }
    cmd.setNavigateParams(navBuilder)
    return cmd.build()
  }
}

class CompositeAction(val actions: List<AetherAction>) : AetherAction() {
  override fun toProtoCommand(): Command {
    val builder = Command.newBuilder().setType(CommandType.COMMAND_TYPE_PARALLEL)
    val parallel = ParallelCommandParams.newBuilder()
    for (a in actions) {
      parallel.addCommands(a.toProtoCommand())
    }
    return builder.setParallelCommandParams(parallel).build()
  }
}

class DelayedAction(val delayMs: Int, val action: AetherAction) : AetherAction() {
  override fun toProtoCommand(): Command {
    val cmd = Command.newBuilder().setType(CommandType.COMMAND_TYPE_DELAYED)
    val delayedParams =
      DelayedCommandParams.newBuilder().setDelayMs(delayMs).setCommand(action.toProtoCommand())
    return cmd.setDelayedCommandParams(delayedParams).build()
  }
}

class SerializeFormAction(
  val formNodeId: String,
  val targetBinding: String = "\${'$'}form",
  val targetStateKey: String = "",
) : AetherAction() {
  override fun toProtoCommand(): Command {
    val serializeParams =
      SerializeFormParams.newBuilder()
        .setFormNodeId(formNodeId)
        .setTargetBinding(targetBinding)
        .setTargetStateKey(targetStateKey)
    return Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_SERIALIZE_FORM)
      .setSerializeFormParams(serializeParams)
      .build()
  }
}

class BatchAction(val actions: List<AetherAction>) : AetherAction() {
  override fun toProtoCommand(): Command {
    val batchParams = BatchParams.newBuilder()
    for (a in actions) batchParams.addCommands(a.toProtoCommand())
    return Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_BATCH)
      .setBatchParams(batchParams)
      .build()
  }
}

class ShareAction(
  val title: String,
  val url: String,
  val text: String = "",
  val dialogTitle: String = "",
) : AetherAction() {
  override fun toProtoCommand(): Command =
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_SHARE)
      .setShareParams(
        ShareParams.newBuilder()
          .setTitle(title)
          .setUrl(url)
          .setText(text)
          .setDialogTitle(dialogTitle)
      )
      .build()
}

fun delayed(delayMs: Int, action: AetherAction): AetherAction = DelayedAction(delayMs, action)

fun batch(vararg actions: AetherAction): AetherAction = BatchAction(actions.toList())

fun batch(actions: List<AetherAction>): AetherAction = BatchAction(actions)

// `actions(...)` and `sequence(...)` run in order (the compiler lowers them to
// consecutive commands); only `parallel(...)` is a PARALLEL command.
fun actions(vararg actions: AetherAction): AetherAction = BatchAction(actions.toList())

fun parallel(vararg actions: AetherAction): AetherAction = CompositeAction(actions.toList())

fun sequence(vararg actions: AetherAction): AetherAction = BatchAction(actions.toList())

fun serializeForm(
  formNodeId: String,
  targetBinding: String = "\${'$'}form",
  targetStateKey: String = "",
): AetherAction = SerializeFormAction(formNodeId, targetBinding, targetStateKey)

fun share(title: String, url: String, text: String = "", dialogTitle: String = ""): AetherAction =
  ShareAction(title, url, text, dialogTitle)

fun updateState(key: String, expression: AetherExpression): AetherAction =
  UpdateStateAction(key, expression)

fun updateState(key: String, value: Any): AetherAction = UpdateStateAction(key, toExpr(value))

fun setState(key: String, expression: AetherExpression): AetherAction =
  UpdateStateAction(key, expression)

fun setState(key: String, value: Any): AetherAction = UpdateStateAction(key, toExpr(value))

fun SetState(key: String, expression: AetherExpression): AetherAction = setState(key, expression)

fun SetState(key: String, value: Any): AetherAction = setState(key, value)

fun toggleState(key: String): AetherAction {
  val cmd =
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_TOGGLE_STATE)
      .setToggleStateParams(ToggleStateParams.newBuilder().setKey(key))
      .build()
  return CommandAction(cmd)
}

fun navigate(
  route: String = "",
  prefetch: String? = null,
  replace: Boolean = false,
  transition: String? = null,
  historyDelta: Int = 0,
): AetherAction {
  if (historyDelta != 0) {
    return CommandAction(
      Command.newBuilder()
        .setType(CommandType.COMMAND_TYPE_NAVIGATE)
        .setNavigateParams(
          NavigateParams.newBuilder().setHistoryDelta(historyDelta).setReplace(replace).build()
        )
        .build()
    )
  }
  return NavigateAction(route, prefetch, replace, transition)
}

fun navigate(
  route: AetherExpression,
  prefetch: String? = null,
  replace: Boolean = false,
  transition: String? = null,
): AetherAction = NavigateAction(route, prefetch, replace, transition)

fun navigate(delta: Int): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_NAVIGATE)
      .setNavigateParams(NavigateParams.newBuilder().setHistoryDelta(delta).build())
      .build()
  )

object History {
  fun go(delta: Int): AetherAction = navigate(delta)
}

val history: History = History

fun setLocale(locale: String = ""): AetherAction {
  val cmd =
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_SET_LOCALE)
      .setSetLocaleParams(SetLocaleParams.newBuilder().setLocale(locale).build())
      .build()
  return CommandAction(cmd)
}

fun setLocale(localeExpr: AetherExpression): AetherAction {
  val slp = SetLocaleParams.newBuilder()
  if (localeExpr.isDynamic) {
    slp.setLocaleExpr(localeExpr.toProtoAST())
  } else {
    slp.setLocale(stripQuotes(localeExpr.serializeForLegacy()))
  }
  val cmd =
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_SET_LOCALE)
      .setSetLocaleParams(slp.build())
      .build()
  return CommandAction(cmd)
}

object AetherMcpApp {
  fun callTool(name: Any, args: Any? = null): AetherAction =
    CommandAction(Command.getDefaultInstance())

  fun callServerTool(name: Any, args: Any? = null): AetherAction =
    CommandAction(Command.getDefaultInstance())

  fun sendMessage(content: Any, role: String = "user"): AetherAction =
    CommandAction(Command.getDefaultInstance())

  fun updateModelContext(context: Any): AetherAction = CommandAction(Command.getDefaultInstance())

  fun openLink(url: Any): AetherAction = CommandAction(Command.getDefaultInstance())

  fun requestDisplayMode(mode: Any): AetherAction = CommandAction(Command.getDefaultInstance())

  fun downloadFile(contents: Any): AetherAction = CommandAction(Command.getDefaultInstance())

  fun requestTeardown(): AetherAction = CommandAction(Command.getDefaultInstance())

  fun onTeardown(fn: () -> Any?): AetherAction = CommandAction(Command.getDefaultInstance())
}

object Aether {
  val auth: AetherAuth = AetherAuth
  val notifications: AetherNotifications = AetherNotifications
  val mcpApp: AetherMcpApp = AetherMcpApp

  fun setLocale(locale: String = ""): AetherAction = com.google.aetherux.dsl.setLocale(locale)

  fun setLocale(localeExpr: AetherExpression): AetherAction =
    com.google.aetherux.dsl.setLocale(localeExpr)

  /**
   * Calls the app's host function [id] with named [args]: `Aether.host("acme.logEvent", "name" to
   * "opened")`. Each platform runs what the app registered under [id] (`src/host_functions/`,
   * host_functions.md); one with nothing registered logs the call and skips it. Values may be state
   * reads; they are evaluated when the command runs. Trusted routes only, unless the function
   * allows untrusted ones.
   */
  fun host(id: String, vararg args: Pair<String, Any?>): AetherAction {
    val params = InvokeHostFunctionParams.newBuilder().setFunctionId(id)
    for ((name, value) in args) params.putArgs(name, toExpr(value).toProtoAST())
    return CommandAction(
      Command.newBuilder()
        .setType(CommandType.COMMAND_TYPE_INVOKE_HOST_FUNCTION)
        .setInvokeHostFunctionParams(params.build())
        .build()
    )
  }
}

fun back(): AetherAction {
  val cmd =
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_NAVIGATE)
      .setNavigateParams(NavigateParams.newBuilder().setHistoryDelta(-1).build())
      .build()
  return CommandAction(cmd)
}

fun focus(nodeId: String, selectAll: Boolean = false): AetherAction {
  val cmd =
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_FOCUS_NODE)
      .setFocusNodeParams(
        FocusNodeParams.newBuilder().setTargetNodeId(nodeId).setSelectAll(selectAll).build()
      )
      .build()
  return CommandAction(cmd)
}

fun blur(nodeId: String): AetherAction {
  val cmd =
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_BLUR_NODE)
      .setBlurNodeParams(BlurNodeParams.newBuilder().setTargetNodeId(nodeId).build())
      .build()
  return CommandAction(cmd)
}

fun scrollIntoView(
  nodeId: String,
  animated: Boolean = true,
  alignBlock: String = "start",
): AetherAction {
  val cmd =
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_SCROLL_INTO_VIEW)
      .setScrollIntoViewParams(
        ScrollIntoViewParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setAnimated(animated)
          .setAlignBlock(alignBlock)
          .build()
      )
      .build()
  return CommandAction(cmd)
}

fun scroll(nodeId: String, x: Float = 0f, y: Float = 0f, animated: Boolean = true): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_SCROLL_NODE)
      .setScrollNodeParams(
        ScrollNodeParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setX(x)
          .setY(y)
          .setRelative(false)
          .setAnimated(animated)
          .build()
      )
      .build()
  )

fun scrollTo(nodeId: String, x: Float = 0f, y: Float = 0f, animated: Boolean = true): AetherAction =
  scroll(nodeId, x, y, animated)

fun scrollBy(nodeId: String, x: Float = 0f, y: Float = 0f, animated: Boolean = true): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_SCROLL_NODE)
      .setScrollNodeParams(
        ScrollNodeParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setDeltaX(x)
          .setDeltaY(y)
          .setRelative(true)
          .setAnimated(animated)
          .build()
      )
      .build()
  )

fun mediaPlay(nodeId: String): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_PLAY)
          .build()
      )
      .build()
  )

fun mediaPause(nodeId: String): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_PAUSE)
          .build()
      )
      .build()
  )

fun mediaStop(nodeId: String): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_STOP)
          .build()
      )
      .build()
  )

fun mediaSeek(nodeId: String, seconds: Float): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_SEEK)
          .setSeekTimeSeconds(seconds)
          .build()
      )
      .build()
  )

fun mediaMuted(nodeId: String, muted: Boolean): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_SET_MUTED)
          .setMuted(muted)
          .build()
      )
      .build()
  )

fun mediaVolume(nodeId: String, volume: Float): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_SET_VOLUME)
          .setVolume(volume)
          .build()
      )
      .build()
  )

fun mediaTogglePlay(nodeId: String): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_TOGGLE_PLAY)
          .build()
      )
      .build()
  )

fun mediaSeekBy(nodeId: String, deltaSeconds: Float): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_SEEK_RELATIVE)
          .setSeekTimeSeconds(deltaSeconds)
          .build()
      )
      .build()
  )

fun mediaToggleMute(nodeId: String): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_TOGGLE_MUTE)
          .build()
      )
      .build()
  )

fun mediaPlaybackRate(nodeId: String, rate: Float): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_SET_PLAYBACK_RATE)
          .setPlaybackRate(rate)
          .build()
      )
      .build()
  )

fun mediaEnterFullscreen(nodeId: String): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_ENTER_FULLSCREEN)
          .build()
      )
      .build()
  )

fun mediaExitFullscreen(nodeId: String): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_EXIT_FULLSCREEN)
          .build()
      )
      .build()
  )

fun mediaToggleFullscreen(nodeId: String): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_TOGGLE_FULLSCREEN)
          .build()
      )
      .build()
  )

/** Picture-in-picture (STATE_SEMANTICS.md §23); ignored unless the node sets `pip`. */
fun mediaEnterPip(nodeId: String): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_ENTER_PIP)
          .build()
      )
      .build()
  )

/** Leaves picture-in-picture. */
fun mediaExitPip(nodeId: String): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_EXIT_PIP)
          .build()
      )
      .build()
  )

/** Opens the AirPlay / Remote Playback / Cast route picker; needs `remotePlayback`. */
fun mediaRequestRemotePlayback(nodeId: String): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_MEDIA_CONTROL)
      .setMediaControlParams(
        MediaControlParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setCommand(MediaCommand.MEDIA_COMMAND_REQUEST_REMOTE_PLAYBACK)
          .build()
      )
      .build()
  )

fun dialog(
  nodeId: String,
  open: Boolean = true,
  modal: Boolean = true,
  targetStateKey: String = "",
  targetBinding: String = "",
): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_DIALOG)
      .setDialogParams(
        DialogParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setOpen(open)
          .setModal(modal)
          .setTargetStateKey(targetStateKey)
          .setTargetBinding(targetBinding)
          .setDialogType(DialogParams.DialogType.CUSTOM)
          .build()
      )
      .build()
  )

fun dialogOpen(
  nodeId: String,
  modal: Boolean = true,
  targetStateKey: String = "",
  targetBinding: String = "",
): AetherAction =
  dialog(
    nodeId,
    open = true,
    modal = modal,
    targetStateKey = targetStateKey,
    targetBinding = targetBinding,
  )

fun dialogClose(nodeId: String): AetherAction = dialog(nodeId, open = false)

/**
 * An alert with one button. [onConfirm] runs when it is pressed and [onCancel] when the alert is
 * dismissed (back, Escape, the scrim); both run only on a trusted route (STATE_SEMANTICS §7).
 */
fun alert(
  message: String,
  title: String = "",
  targetStateKey: String = "",
  targetBinding: String = "",
  confirmLabel: String = "",
  onConfirm: AetherAction? = null,
  onCancel: AetherAction? = null,
): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_DIALOG)
      .setDialogParams(
        DialogParams.newBuilder()
          .setDialogType(DialogParams.DialogType.ALERT)
          .setOpen(true)
          .setMessage(message)
          .setTitle(title)
          .setTargetStateKey(targetStateKey)
          .setTargetBinding(targetBinding)
          .setConfirmLabel(confirmLabel)
          .also { b -> onConfirm?.let { b.addOnConfirm(it.toProtoCommand()) } }
          .also { b -> onCancel?.let { b.addOnCancel(it.toProtoCommand()) } }
          .build()
      )
      .build()
  )

/**
 * A confirm. The answer (`true`/`false`) is written to [targetStateKey] / [targetBinding] first,
 * then [onConfirm] or [onCancel] runs; a dismissal is a cancel. On an untrusted route the dialog is
 * a notice that writes and runs nothing (STATE_SEMANTICS §7).
 */
fun confirm(
  message: String,
  title: String = "",
  targetStateKey: String = "",
  targetBinding: String = "",
  confirmLabel: String = "",
  cancelLabel: String = "",
  onConfirm: AetherAction? = null,
  onCancel: AetherAction? = null,
): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_DIALOG)
      .setDialogParams(
        DialogParams.newBuilder()
          .setDialogType(DialogParams.DialogType.CONFIRM)
          .setOpen(true)
          .setMessage(message)
          .setTitle(title)
          .setTargetStateKey(targetStateKey)
          .setTargetBinding(targetBinding)
          .setConfirmLabel(confirmLabel)
          .setCancelLabel(cancelLabel)
          .also { b -> onConfirm?.let { b.addOnConfirm(it.toProtoCommand()) } }
          .also { b -> onCancel?.let { b.addOnCancel(it.toProtoCommand()) } }
          .build()
      )
      .build()
  )

fun toggleClass(nodeId: String, className: String, toggle: Boolean = true): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_TOGGLE_CLASS)
      .setToggleClassParams(
        ToggleClassParams.newBuilder()
          .setTargetNodeId(nodeId)
          .setClassName(className)
          .setToggle(toggle)
          .build()
      )
      .build()
  )

fun addClass(nodeId: String, className: String): AetherAction = toggleClass(nodeId, className, true)

fun removeClass(nodeId: String, className: String): AetherAction =
  toggleClass(nodeId, className, false)

fun setMetadata(title: String): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_SET_METADATA)
      .setSetMetadataParams(SetMetadataParams.newBuilder().setTitle(title).build())
      .build()
  )

fun setTitle(title: String): AetherAction = setMetadata(title)

fun haptic(
  pattern: HapticPattern = HapticPattern.HAPTIC_PATTERN_IMPACT_LIGHT,
  durationMs: Int = 0,
  intensity: Float = 0f,
): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_HAPTIC)
      .setHapticParams(
        HapticParams.newBuilder()
          .setPattern(pattern)
          .setDurationMs(durationMs)
          .setIntensity(intensity)
          .build()
      )
      .build()
  )

fun haptic(pattern: String, durationMs: Int = 0, intensity: Float = 0f): AetherAction =
  haptic(HapticPattern.HAPTIC_PATTERN_IMPACT_MEDIUM, durationMs, intensity)

object Clipboard {
  fun writeText(text: String, targetStateKey: String = ""): AetherAction =
    CommandAction(
      Command.newBuilder()
        .setType(CommandType.COMMAND_TYPE_CLIPBOARD)
        .setClipboardParams(
          ClipboardParams.newBuilder()
            .setAction(ClipboardParams.Action.WRITE)
            .setText(text)
            .setTargetStateKey(targetStateKey)
            .build()
        )
        .build()
    )

  fun writeText(expr: AetherExpression, targetStateKey: String = ""): AetherAction =
    CommandAction(
      Command.newBuilder()
        .setType(CommandType.COMMAND_TYPE_CLIPBOARD)
        .setClipboardParams(
          ClipboardParams.newBuilder()
            .setAction(ClipboardParams.Action.WRITE)
            .setText(expr.toString())
            .setTargetStateKey(targetStateKey)
            .build()
        )
        .build()
    )

  fun readText(targetStateKey: String = "", targetBinding: String = ""): AetherAction =
    CommandAction(
      Command.newBuilder()
        .setType(CommandType.COMMAND_TYPE_CLIPBOARD)
        .setClipboardParams(
          ClipboardParams.newBuilder()
            .setAction(ClipboardParams.Action.READ)
            .setTargetStateKey(targetStateKey)
            .setTargetBinding(targetBinding)
            .build()
        )
        .build()
    )

  fun read(targetStateKey: String = "", targetBinding: String = ""): AetherAction =
    readText(targetStateKey, targetBinding)
}

val clipboard: Clipboard = Clipboard

fun clipboardWrite(text: String, targetStateKey: String = ""): AetherAction =
  clipboard.writeText(text, targetStateKey)

fun clipboardWriteText(text: String, targetStateKey: String = ""): AetherAction =
  clipboard.writeText(text, targetStateKey)

fun clipboardRead(targetStateKey: String = "", targetBinding: String = ""): AetherAction =
  clipboard.readText(targetStateKey, targetBinding)

fun clipboardReadText(targetStateKey: String = "", targetBinding: String = ""): AetherAction =
  clipboard.readText(targetStateKey, targetBinding)

/**
 * A `COMMAND_TYPE_CAMERA`. [onSuccess] runs after the result is written; [onError] runs after the
 * error message is written to [errorStateKey] ("Cancelled" when the user dismissed the camera;
 * STATE_SEMANTICS.md §19).
 */
private fun buildCameraAction(
  action: CameraParams.Action,
  targetStateKey: String = "",
  targetBinding: String = "",
  facing: String = "back",
  quality: Float = 0.85f,
  allowEditing: Boolean = true,
  onSuccess: Any? = null,
  onError: Any? = null,
  errorStateKey: String = "",
): AetherAction {
  val facingEnum =
    when (facing.lowercase()) {
      "default" -> CameraParams.Facing.FACING_DEFAULT
      "front",
      "user" -> CameraParams.Facing.FACING_FRONT
      else -> CameraParams.Facing.FACING_BACK
    }
  val cp =
    CameraParams.newBuilder()
      .setAction(action)
      .setFacing(facingEnum)
      .setQuality(quality)
      .setAllowEditing(allowEditing)
  if (targetStateKey.isNotEmpty()) cp.setTargetStateKey(targetStateKey)
  if (targetBinding.isNotEmpty()) cp.setTargetBinding(targetBinding)
  if (errorStateKey.isNotEmpty()) cp.setErrorStateKey(errorStateKey)
  (onSuccess as? AetherAction)?.let { cp.addOnSuccess(it.toProtoCommand()) }
  (onError as? AetherAction)?.let { cp.addOnError(it.toProtoCommand()) }
  return CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_CAMERA)
      .setCameraParams(cp.build())
      .build()
  )
}

fun cameraScanQr(
  targetStateKey: String = "",
  targetBinding: String = "",
  facing: String = "back",
  quality: Float = 0.85f,
  allowEditing: Boolean = true,
  onSuccess: Any? = null,
  onError: Any? = null,
  errorStateKey: String = "",
): AetherAction =
  buildCameraAction(
    CameraParams.Action.SCAN_QR,
    targetStateKey,
    targetBinding,
    facing,
    quality,
    allowEditing,
    onSuccess,
    onError,
    errorStateKey,
  )

fun cameraCapturePhoto(
  targetStateKey: String = "",
  targetBinding: String = "",
  facing: String = "back",
  quality: Float = 0.85f,
  allowEditing: Boolean = true,
  onSuccess: Any? = null,
  onError: Any? = null,
  errorStateKey: String = "",
): AetherAction =
  buildCameraAction(
    CameraParams.Action.CAPTURE_PHOTO,
    targetStateKey,
    targetBinding,
    facing,
    quality,
    allowEditing,
    onSuccess,
    onError,
    errorStateKey,
  )

fun cameraPickImage(
  targetStateKey: String = "",
  targetBinding: String = "",
  facing: String = "back",
  quality: Float = 0.85f,
  allowEditing: Boolean = true,
  onSuccess: Any? = null,
  onError: Any? = null,
  errorStateKey: String = "",
): AetherAction =
  buildCameraAction(
    CameraParams.Action.PICK_IMAGE,
    targetStateKey,
    targetBinding,
    facing,
    quality,
    allowEditing,
    onSuccess,
    onError,
    errorStateKey,
  )

fun cameraRequestPermission(
  targetStateKey: String = "",
  targetBinding: String = "",
  facing: String = "back",
  quality: Float = 0.85f,
  allowEditing: Boolean = true,
  onSuccess: Any? = null,
  onError: Any? = null,
  errorStateKey: String = "",
): AetherAction =
  buildCameraAction(
    CameraParams.Action.REQUEST_PERMISSION,
    targetStateKey,
    targetBinding,
    facing,
    quality,
    allowEditing,
    onSuccess,
    onError,
    errorStateKey,
  )

object Camera {
  fun scanQr(
    targetStateKey: String = "",
    targetBinding: String = "",
    facing: String = "back",
    quality: Float = 0.85f,
    allowEditing: Boolean = true,
    onSuccess: Any? = null,
    onError: Any? = null,
    errorStateKey: String = "",
  ): AetherAction =
    cameraScanQr(
      targetStateKey,
      targetBinding,
      facing,
      quality,
      allowEditing,
      onSuccess,
      onError,
      errorStateKey,
    )

  fun capturePhoto(
    targetStateKey: String = "",
    targetBinding: String = "",
    facing: String = "back",
    quality: Float = 0.85f,
    allowEditing: Boolean = true,
    onSuccess: Any? = null,
    onError: Any? = null,
    errorStateKey: String = "",
  ): AetherAction =
    cameraCapturePhoto(
      targetStateKey,
      targetBinding,
      facing,
      quality,
      allowEditing,
      onSuccess,
      onError,
      errorStateKey,
    )

  fun pickImage(
    targetStateKey: String = "",
    targetBinding: String = "",
    facing: String = "back",
    quality: Float = 0.85f,
    allowEditing: Boolean = true,
    onSuccess: Any? = null,
    onError: Any? = null,
    errorStateKey: String = "",
  ): AetherAction =
    cameraPickImage(
      targetStateKey,
      targetBinding,
      facing,
      quality,
      allowEditing,
      onSuccess,
      onError,
      errorStateKey,
    )

  fun requestPermission(
    targetStateKey: String = "",
    targetBinding: String = "",
    facing: String = "back",
    quality: Float = 0.85f,
    allowEditing: Boolean = true,
    onSuccess: Any? = null,
    onError: Any? = null,
    errorStateKey: String = "",
  ): AetherAction =
    cameraRequestPermission(
      targetStateKey,
      targetBinding,
      facing,
      quality,
      allowEditing,
      onSuccess,
      onError,
      errorStateKey,
    )
}

val camera: Camera = Camera

class ActionError(val message: String = "")

class AuthError(val error: String = "", val message: String = "")

private fun buildAuthAction(
  op: AuthParams.Op,
  accountId: Any? = null,
  loginHint: String = "",
  onSuccess: Any? = null,
  onError: Any? = null,
): AetherAction {
  val ap = AuthParams.newBuilder().setOp(op)
  if (loginHint.isNotEmpty()) ap.setLoginHint(loginHint)
  when (accountId) {
    is String -> if (accountId.isNotEmpty()) ap.setAccountId(accountId)
    is AetherExpression -> {
      if (accountId.isDynamic) {
        ap.setAccountIdExpr(accountId.toProtoAST())
      } else {
        val s = stripQuotes(accountId.serializeForLegacy())
        if (s.isNotEmpty()) ap.setAccountId(s)
      }
    }
  }
  (onSuccess as? AetherAction)?.let { ap.addOnSuccess(it.toProtoCommand()) }
  (onError as? AetherAction)?.let { ap.addOnError(it.toProtoCommand()) }
  return CommandAction(
    Command.newBuilder().setType(CommandType.COMMAND_TYPE_AUTH).setAuthParams(ap.build()).build()
  )
}

object AetherAuth {
  fun signIn(loginHint: String = "", onSuccess: Any? = null, onError: Any? = null): AetherAction =
    buildAuthAction(
      AuthParams.Op.AUTH_OP_SIGN_IN,
      loginHint = loginHint,
      onSuccess = onSuccess,
      onError = onError,
    )

  fun signOut(onSuccess: Any? = null, onError: Any? = null): AetherAction =
    buildAuthAction(AuthParams.Op.AUTH_OP_SIGN_OUT, onSuccess = onSuccess, onError = onError)

  fun switchAccount(accountId: Any, onSuccess: Any? = null, onError: Any? = null): AetherAction =
    buildAuthAction(
      AuthParams.Op.AUTH_OP_SWITCH_ACCOUNT,
      accountId = accountId,
      onSuccess = onSuccess,
      onError = onError,
    )

  fun refresh(onSuccess: Any? = null, onError: Any? = null): AetherAction =
    buildAuthAction(AuthParams.Op.AUTH_OP_REFRESH, onSuccess = onSuccess, onError = onError)
}

val auth: AetherAuth = AetherAuth

private fun buildNotificationsAction(
  op: NotificationsParams.Op,
  onSuccess: Any? = null,
  onError: Any? = null,
): AetherAction {
  val np = NotificationsParams.newBuilder().setOp(op)
  (onSuccess as? AetherAction)?.let { np.addOnSuccess(it.toProtoCommand()) }
  (onError as? AetherAction)?.let { np.addOnError(it.toProtoCommand()) }
  return CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_NOTIFICATIONS)
      .setNotificationsParams(np.build())
      .build()
  )
}

object AetherNotifications {
  fun requestPermission(onSuccess: Any? = null, onError: Any? = null): AetherAction =
    buildNotificationsAction(
      NotificationsParams.Op.NOTIFICATIONS_OP_REQUEST_PERMISSION,
      onSuccess = onSuccess,
      onError = onError,
    )

  fun register(onSuccess: Any? = null, onError: Any? = null): AetherAction =
    buildNotificationsAction(
      NotificationsParams.Op.NOTIFICATIONS_OP_REGISTER,
      onSuccess = onSuccess,
      onError = onError,
    )

  fun unregister(onSuccess: Any? = null, onError: Any? = null): AetherAction =
    buildNotificationsAction(
      NotificationsParams.Op.NOTIFICATIONS_OP_UNREGISTER,
      onSuccess = onSuccess,
      onError = onError,
    )
}

val notifications: AetherNotifications = AetherNotifications

fun serverAction(
  url: String,
  params: Map<String, Any?> = emptyMap(),
  targetStateKey: String = "",
  targetBinding: String = "",
  errorStateKey: String = "",
  encType: String = "",
  optimisticState: Any? = null,
  rollbackOnError: Boolean = false,
  rollbackId: String = "",
  onSuccess: Any? = null,
  onError: Any? = null,
): AetherAction {
  val builder = ServerActionParams.newBuilder().setUrl(url)
  for ((k, v) in params) {
    if (v != null) {
      builder.putParams(k, AetherLiterals.fromValue(v))
    }
  }
  if (targetStateKey.isNotEmpty()) builder.setTargetStateKey(targetStateKey)
  if (targetBinding.isNotEmpty()) builder.setTargetBinding(targetBinding)
  if (errorStateKey.isNotEmpty()) builder.setErrorStateKey(errorStateKey)
  if (encType.isNotEmpty()) {
    when (encType.trim().lowercase()) {
      "application/json",
      "json" -> builder.setEncType(FormEncType.FORM_ENC_TYPE_JSON)
      "application/x-www-form-urlencoded",
      "urlencoded" -> builder.setEncType(FormEncType.FORM_ENC_TYPE_URL_ENCODED)
      "multipart/form-data",
      "multipart" -> builder.setEncType(FormEncType.FORM_ENC_TYPE_MULTIPART)
      "text/plain",
      "text" -> builder.setEncType(FormEncType.FORM_ENC_TYPE_TEXT_PLAIN)
    }
  }
  if (optimisticState is AetherExpression) builder.setOptimisticState(optimisticState.toProtoAST())
  if (rollbackOnError) builder.setRollbackOnError(true)
  if (rollbackId.isNotEmpty()) builder.setRollbackId(rollbackId)
  (onSuccess as? AetherAction)?.let { builder.addOnSuccess(it.toProtoCommand()) }
  (onError as? AetherAction)?.let { builder.addOnError(it.toProtoCommand()) }
  return CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_SERVER_ACTION)
      .setServerActionParams(builder.build())
      .build()
  )
}

fun dispatchAction(
  url: String,
  params: Map<String, Any?> = emptyMap(),
  targetStateKey: String = "",
  targetBinding: String = "",
  errorStateKey: String = "",
  encType: String = "",
  optimisticState: Any? = null,
  rollbackOnError: Boolean = false,
  rollbackId: String = "",
  onSuccess: Any? = null,
  onError: Any? = null,
): AetherAction =
  serverAction(
    url,
    params,
    targetStateKey,
    targetBinding,
    errorStateKey,
    encType,
    optimisticState,
    rollbackOnError,
    rollbackId,
    onSuccess,
    onError,
  )

/** Re-fetches a declared resource; `force` bypasses the stale-time check. */
fun fetchResource(id: String, force: Boolean = false, url: String = ""): AetherAction {
  val p = FetchResourceParams.newBuilder().setResourceId(id).setForceRefetch(force)
  if (url.isNotEmpty()) p.setUrl(url)
  return CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_FETCH_RESOURCE)
      .setFetchResourceParams(p.build())
      .build()
  )
}

/** Marks every resource whose tags match [tagPattern] (glob) stale. */
fun invalidateResources(tagPattern: String): AetherAction =
  CommandAction(
    Command.newBuilder()
      .setType(CommandType.COMMAND_TYPE_INVALIDATE_RESOURCES)
      .setInvalidateResourcesParams(
        InvalidateResourcesParams.newBuilder().setTagPattern(tagPattern).build()
      )
      .build()
  )
