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

/**
 * State-store key listing the ids of the `ERROR_BOUNDARY`s showing their `FALLBACK`, separated by
 * whitespace (`core/layout_solver/README.md` §7 rule 4e). A `LAZY_VIEW` whose load fails marks its
 * nearest boundary, and clears the mark once it loads.
 */
internal const val ERROR_BOUNDARIES_KEY = "sys.error_boundaries"

/** Whether the [ERROR_BOUNDARIES_KEY] value [errored] lists boundary [id]. */
internal fun isErroredBoundary(errored: String?, id: String?): Boolean =
  !id.isNullOrEmpty() && errored != null && errored.split(WHITESPACE).any { it == id }

private val WHITESPACE = Regex("\\s+")

/**
 * The id of [node]'s nearest `ERROR_BOUNDARY` ancestor in viewport [vp], or null when it has none
 * (or the boundary has no id, so it cannot be marked).
 */
internal fun nearestErrorBoundaryId(vp: Long, node: UpbNode): String? {
  var parent = UpbNode(UpbTreeBridge.nativeTreeParent(vp, node.handle))
  var depth = 0
  while (parent.isValid && depth++ < MAX_ANCESTOR_DEPTH) {
    if (parent.nodeTypeVal(vp) == ClientNodeType.ERROR_BOUNDARY) {
      return parent.id(vp).takeIf { it.isNotEmpty() }
    }
    parent = UpbNode(UpbTreeBridge.nativeTreeParent(vp, parent.handle))
  }
  return null
}

/** Adds ([errored]) or removes boundary [id] in [ERROR_BOUNDARIES_KEY]. Call on the main thread. */
internal fun markErrorBoundary(stateStore: StateStore, id: String, errored: Boolean) {
  val current =
    stateStore.getState(ERROR_BOUNDARIES_KEY).orEmpty().split(WHITESPACE).filter { it.isNotEmpty() }
  val next = if (errored) (current + id).distinct() else current.filter { it != id }
  if (next != current) stateStore.setState(ERROR_BOUNDARIES_KEY, next.joinToString(" "))
}

private const val MAX_ANCESTOR_DEPTH = 256
