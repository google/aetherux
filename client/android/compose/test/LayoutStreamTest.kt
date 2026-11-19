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

package com.google.aetherux

import android.os.Looper
import com.google.aetherux.protocol.InsertNode
import com.google.aetherux.protocol.LayoutResponse
import com.google.aetherux.protocol.NodeType
import com.google.aetherux.protocol.TreePatch
import com.google.aetherux.protocol.TreePatches
import com.google.aetherux.protocol.UINode
import com.google.aetherux.protocol.UIScreen
import com.google.aetherux.protocol.UpbByteString
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.LayoutStream
import com.google.aetherux.render.LayoutStreamReader
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.applySerializedLayout
import com.google.aetherux.render.readLayoutStreamShell
import com.google.common.truth.Truth.assertThat
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream
import org.junit.Assert.assertThrows
import org.junit.BeforeClass
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** Native streamed layouts (STATE_SEMANTICS.md §27 rule 6). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class LayoutStreamTest {
  @get:Rule val mainLooperDrain = MainLooperDrainRule()

  companion object {
    @BeforeClass
    @JvmStatic
    fun setupNativeLibraries() {
      System.loadLibrary("aether_client_core_shared")
    }
  }

  /** `payload` as one frame: a varint length, then the bytes. */
  private fun frame(payload: ByteArray): ByteArray {
    val out = ByteArrayOutputStream()
    var len = payload.size
    while (len >= 0x80) {
      out.write((len and 0x7f) or 0x80)
      len = len ushr 7
    }
    out.write(len)
    out.write(payload)
    return out.toByteArray()
  }

  /** Hands out [bytes] one at a time, as a slow network might. */
  private class TrickleStream(private val bytes: ByteArray) : InputStream() {
    private var pos = 0

    override fun read(): Int = if (pos < bytes.size) bytes[pos++].toInt() and 0xff else -1

    override fun read(b: ByteArray, off: Int, len: Int): Int {
      if (pos >= bytes.size) return -1
      if (len == 0) return 0
      b[off] = bytes[pos++]
      return 1
    }
  }

  @Test
  fun framesSplitOutHoweverTheBytesArrive() {
    val big = ByteArray(300) { 7 }
    val stream = frame("shell".toByteArray()) + frame(ByteArray(0)) + frame(big)
    val reader = LayoutStreamReader(TrickleStream(stream))
    assertThat(String(reader.nextFrame()!!)).isEqualTo("shell")
    assertThat(reader.nextFrame()!!.size).isEqualTo(0)
    assertThat(reader.nextFrame()!!.toList()).isEqualTo(big.toList())
    assertThat(reader.nextFrame()).isNull()
    assertThat(LayoutStream.isStream("application/x-aether-layout-stream; charset=binary")).isTrue()
    assertThat(LayoutStream.isStream("application/octet-stream")).isFalse()
  }

  @Test
  fun aStreamCutInsideAFrameFails() {
    val stream = frame("shell".toByteArray()) + frame("content".toByteArray())
    val reader = LayoutStreamReader(stream.copyOf(stream.size - 2).inputStream())
    assertThat(String(reader.nextFrame()!!)).isEqualTo("shell")
    assertThrows(IOException::class.java) { reader.nextFrame() }
  }

  private fun node(id: String, type: NodeType): UINode =
    UINode.newBuilder().setId(id).setType(type).build()

  @Test
  fun theRestOfAStreamFollowsTheShellIntoTheViewport() {
    val suspense =
      node("s", NodeType.NODE_TYPE_SUSPENSE)
        .toBuilder()
        .addChildren(node("", NodeType.NODE_TYPE_FALLBACK))
        .build()
    val root = node("root", NodeType.NODE_TYPE_BOX).toBuilder().addChildren(suspense).build()
    val shell =
      LayoutResponse.newBuilder()
        .setVisualTree(
          UpbByteString.copyFrom(TestLinker.linked(UIScreen.newBuilder().setRoot(root).build()))
        )
        .addStreamedSuspenseIds("s")
        .build()
        .toByteArray()
    val insert =
      InsertNode.newBuilder()
        .setParentId("s")
        .setIndex(1)
        .setNode(TestLinker.linkedNode(node("t", NodeType.NODE_TYPE_TEXT)))
        .build()
    val patches =
      TreePatches.newBuilder().addPatches(TreePatch.newBuilder().setInsert(insert).build()).build()
    val content =
      LayoutResponse.newBuilder()
        .setTreePatches(patches)
        .addSettledSuspenseIds("s")
        .build()
        .toByteArray()

    val bytes = readLayoutStreamShell((frame(shell) + frame(content)).inputStream(), onClose = {})
    assertThat(bytes!!.toList()).isEqualTo(shell.toList())

    val stateStore = StateStore()
    val viewportState = AetherHostState()
    applySerializedLayout(bytes, viewportState, stateStore)
    // The shell's first frame shows the FALLBACK.
    assertThat(stateStore.getState("sys.suspense_pending")).isEqualTo("s")

    // The content frame follows on its own, and the suspense reveals.
    val deadline = System.currentTimeMillis() + 5_000
    while (
      stateStore.getState("sys.suspense_pending")?.isNotEmpty() == true &&
        System.currentTimeMillis() < deadline
    ) {
      shadowOf(Looper.getMainLooper()).idle()
      Thread.sleep(10)
    }
    assertThat(stateStore.getState("sys.suspense_pending").orEmpty()).isEmpty()
    assertThat(stateStore.getState("sys.suspense_sources").orEmpty()).isEmpty()
  }
}
