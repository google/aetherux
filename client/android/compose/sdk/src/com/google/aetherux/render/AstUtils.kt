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

fun ClientExpr.hasStateKey(): Boolean {
  return this.hasIdentExpr() || this.hasSelectExpr()
}

val ClientExpr.stateKey: String?
  get() {
    return when (this.exprKindCase) {
      ClientExpr.ExprKindCase.IDENT_EXPR -> this.identExpr.name
      ClientExpr.ExprKindCase.SELECT_EXPR -> {
        val fields = mutableListOf<String>()
        val rootName = extractSelectPath(this, fields)
        if (rootName != null) {
          fields.reverse()
          if (fields.isEmpty()) rootName else "$rootName.${fields.joinToString(".")}"
        } else {
          null
        }
      }
      else -> null
    }
  }

fun extractSelectPath(node: ClientExpr, fields: MutableList<String>): String? {
  return when (node.exprKindCase) {
    ClientExpr.ExprKindCase.IDENT_EXPR -> node.identExpr.name
    ClientExpr.ExprKindCase.SELECT_EXPR -> {
      fields.add(node.selectExpr.field)
      extractSelectPath(node.selectExpr.operand, fields)
    }
    else -> null
  }
}

/** Enum representing the primitive layout component types. Replaces the UniFFI generated enum. */
enum class ClientNodeType {
  BOX,
  STACK,
  TEXT,
  BUTTON,
  IMAGE,
  INPUT,
  SCROLL_VIEW,
  EACH,
  SCREEN,
  ROUTER,
  ROUTE,
  DIALOG,
  DRAWER,
  CUSTOM,
  SUB_LAYOUT_REF,
  LAZY_VIEW,
  SUSPENSE,
  ERROR_BOUNDARY,
  FALLBACK,
  VIDEO,
  SVG,
  HTML,
  NATIVE_VIEW,
  CHECKBOX,
  RADIO_BUTTON,
  SLIDER,
  SWITCH,
  PICKER,
  DATE_PICKER,
  PROGRESS,
  CAMERA_VIEW,
  CANVAS,
  AUDIO,
  ICON,
  SEGMENTED_CONTROL,
  /** Lays out as [STACK] (see [isStackLayout]), plus the header's primary-action slot. */
  APP_BAR,
  /** Lays out as [STACK] (see [isStackLayout]); the dialog's action-button row. */
  DIALOG_ACTIONS,
}

/**
 * Whether [type] lays out as a `STACK` (flex row/column): `STACK` itself plus the built-ins that
 * `layout.proto` defines as STACK layouts (`APP_BAR`, `DIALOG_ACTIONS`). For sizing and flex only:
 * structural shortcuts (lazy-scroll hoisting, flat classification) treat only a plain `STACK` as a
 * stack, so the APP_BAR / DIALOG_ACTIONS builders always run.
 */
@Suppress("NOTHING_TO_INLINE")
internal inline fun isStackLayout(type: ClientNodeType): Boolean =
  type == ClientNodeType.STACK ||
    type == ClientNodeType.APP_BAR ||
    type == ClientNodeType.DIALOG_ACTIONS

/**
 * The one [ComponentRegistry] key of this built-in: its enum name. Built-ins dispatch by node type
 * only; a `custom_type` never names one.
 */
internal val ClientNodeType.registryKey: String
  get() = name
