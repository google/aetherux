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
 * Where a state key that is about to be written came from. The origin decides how the key is gated
 * in [gatedStateKey]. Mirrors `StateWriteSource` in the iOS SDK (`ServerAction.swift`): the two
 * mobile clients share this table verbatim.
 */
enum class StateWriteSource {
  /** A key authored in the layout: a typed `SET_STATE` / `TOGGLE_STATE`, a form control, a form. */
  LAYOUT_COMMAND,
  /**
   * A key authored in the layout on a server action: `target_state_key`, `target_binding`,
   * `error_state_key`, `rollback_id` and the keys of `optimistic_state`.
   */
  SERVER_ACTION,
  /** A key named by the server itself: a server-action response body or an SSE state payload. */
  SERVER_RESPONSE,
}

/**
 * The key a route may actually write for [key], or `null` when the write must be dropped. This is
 * the single place that decides; every server-action write, every server-response write and every
 * layout-authored write on an untrusted route goes through it.
 *
 * - `sys.` and `_aether` keys are the renderer's own bookkeeping (active route, known routes, focus
 *   target, viewport metrics). Renderer code writes them directly on the store; a server response
 *   or a server action's error/rollback plumbing never may, at any trust level, and an untrusted
 *   layout command never may either. A trusted (host-owned) layout keeps typed `SET_STATE` access
 *   to them because it is the host's own code.
 * - A server response reaching an untrusted route may only write inside `sandbox.`.
 * - An untrusted route's layout-authored `storage.` / `session.` keys are redirected into the
 *   sandbox, so navigation away from the route purges them (`StateStore.purgeSandboxState`).
 */
fun gatedStateKey(key: String, source: StateWriteSource, trusted: Boolean): String? =
  StateStore.gatedStateKey(key, trusted, source.ordinal)

/**
 * The key a form control bound to [key] reads its value from on a route of trust [trusted].
 *
 * A control must read back the key it writes: its writes go through the
 * [StateWriteSource.LAYOUT_COMMAND] gate, so on an untrusted route a `storage.x` control writes
 * `sandbox.storage.x` and must observe that key too, or it would never see its own edits. A key the
 * gate drops (a reserved `sys.` / `_aether` key on an untrusted route) is read unchanged. The iOS
 * controls apply the same rule.
 */
fun controlReadKey(key: String, trusted: Boolean): String = StateStore.controlReadKey(key, trusted)

/**
 * Writes [value] under the gated form of [key], recording sandbox keys for the purge on navigation.
 * Returns the key actually written, or `null` when the gate dropped the write.
 */
fun StateStore.writeGatedState(
  key: String,
  value: String,
  source: StateWriteSource,
  trusted: Boolean,
): String? = writeGatedStateNative(key, value, source, trusted)

/**
 * [writeGatedState] for a raw `fetch` body: with [asJson] the JSON text lands as the value it
 * encodes, without it as the exact text (`await res.text()`), never re-read from its spelling.
 */
fun StateStore.writeGatedTypedState(
  key: String,
  value: String,
  asJson: Boolean,
  source: StateWriteSource,
  trusted: Boolean,
): String? = writeGatedTypedStateNative(key, value, asJson, source, trusted)

/**
 * Writes every `(key, value)` in [changes] through the gate as one batch, so subscribers see a
 * server-action response or an SSE payload land together rather than one key at a time. Returns how
 * many writes the gate let through.
 */
fun StateStore.applyGatedStateChanges(
  changes: List<StateChange>,
  source: StateWriteSource,
  trusted: Boolean,
): Int {
  if (changes.isEmpty()) return 0
  var written = 0
  beginBatch()
  try {
    for (change in changes) {
      if (writeGatedState(change.key, change.value, source, trusted) != null) written++
    }
  } finally {
    commitBatch()
  }
  return written
}

/**
 * The flat writes a protobuf [delta] names: each `state_path` op with its value formatted the way
 * the store holds it (`LiteralValues`, with the deprecated `raw_value_json` as the fallback the
 * Rust core also applies) and a leading `/` dropped, as the Rust core (`apply_state_delta`), the
 * shared JSON parser and iOS (`stateChanges(of:)`) drop it. Ops that target entities, sets, session
 * or storage are not screen state and are skipped, as the JSON parser skips them; so is every verb
 * other than `PATCH_OP_REPLACE`, as the JSON parser and iOS skip them (the gate has no remove).
 */
fun stateChangesOf(delta: ClientStateDelta): List<StateChange> {
  if (delta.operationsCount == 0) return emptyList()
  val out = ArrayList<StateChange>(delta.operationsCount)
  for (op in delta.operationsList) {
    if (op.op != PatchOpType.PATCH_OP_REPLACE) continue
    // Only `state_path` (or the legacy bare `path`) is screen state; the other targets belong to
    // the entity arena, session and storage.
    val rawKey =
      when {
        op.hasStatePath() -> op.statePath
        op.hasEntityId() || op.hasSetId() || op.hasSessionPath() || op.hasStoragePath() -> ""
        else -> op.path
      }
    val key = rawKey.trimStart('/')
    if (key.isEmpty()) continue
    val literal = LiteralValues.literalValueToStateString(op.value)
    val value =
      if (literal.isNotEmpty() || op.rawValueJson.isEmpty()) literal
      else String(op.rawValueJson, Charsets.UTF_8)
    out.add(StateChange(key, value))
  }
  return out
}
