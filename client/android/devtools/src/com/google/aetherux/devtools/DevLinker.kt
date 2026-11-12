/*
 * Copyright 2026 Google LLC
 *
 * Licensed under the Apache License, Version 2.0 (the "License");
 * you may not use this file except in compliance with the License.
 * You may obtain a copy of the License at
 *
 *     http://www.apache.org/licenses/LICENSE-2.0
 *
 * Unless required by applicable law or agreed to in writing, software
 * distributed under the License is distributed on an "AS IS" BASIS,
 * WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 * See the License for the specific language governing permissions and
 * limitations under the License.
 */
package com.google.aetherux.devtools

import com.google.aetherux.render.LayoutCache

/**
 * Links screens built by hand in Kotlin, the way the bundler links compiled ones.
 *
 * The Aether client styles nodes only through the linked style table: a node's inline
 * `layout_style` / `hover_style` / `active_style` is not a styling path. A benchmark or test that
 * assembles `UIScreen` protos in code passes each one through [link] once (outside anything it
 * measures) and mounts the result with `applySerializedLayout`.
 *
 * Dev and benchmark builds only: it loads `libaether_devtools.so`, which apps never ship.
 */
object DevLinker {
  init {
    System.loadLibrary("aether_devtools")
  }

  /**
   * Links the serialized `UIScreen` [screen]: every node's inline styles become shared style sets,
   * appended to one table per process that is loaded into the client before this returns. Returns
   * the linked screen. Link every screen before mounting any of them in a measured section: each
   * call reloads the table.
   */
  @JvmStatic
  fun link(screen: ByteArray): ByteArray {
    val linked = nativeLink(screen) ?: throw IllegalArgumentException("not a UIScreen")
    check(LayoutCache.loadStyleTable(nativeTableBytes())) { "the client rejected the style table" }
    return linked
  }

  @JvmStatic private external fun nativeLink(screen: ByteArray): ByteArray?

  @JvmStatic private external fun nativeTableBytes(): ByteArray
}
