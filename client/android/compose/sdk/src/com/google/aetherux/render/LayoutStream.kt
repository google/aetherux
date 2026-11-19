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

@file:Suppress("GlobalCoroutineDispatchers")

package com.google.aetherux.render

import java.io.Closeable
import java.io.IOException
import java.io.InputStream
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/**
 * Native streamed layouts (STATE_SEMANTICS.md §27 rule 6).
 *
 * A layout request that accepts [CONTENT_TYPE] may be answered with one chunked response of frames:
 * the shell (frame 0, a `LayoutResponse` whose streamed `SUSPENSE`s hold only their `FALLBACK`),
 * then one frame per suspense carrying the `tree_patches` that deliver its content. The fetch reads
 * frame 0 and hands it on as the route's layout; the rest of the response waits in [LayoutStreams]
 * until that layout is applied, and is then applied to the same viewport frame by frame.
 */
object LayoutStream {
  /** The media type of a streamed layout response, and the `Accept` value that asks for one. */
  const val CONTENT_TYPE = "application/x-aether-layout-stream"

  /** The `Accept` header of a layout request: the stream preferred, a whole layout accepted. */
  const val ACCEPT = "$CONTENT_TYPE, application/x-protobuf, application/octet-stream"

  /** Whether a response's `Content-Type` is a streamed layout. */
  fun isStream(contentType: String?): Boolean =
    contentType?.substringBefore(';')?.trim()?.equals(CONTENT_TYPE, ignoreCase = true) == true
}

/**
 * Reads the frames of a streamed layout response from [input] as they arrive. The framing (a varint
 * length, then the payload) is read by the core ([headerOf], `layout_stream_frame_header`).
 */
class LayoutStreamReader(
  private val input: InputStream,
  private val onClose: () -> Unit = {},
  private val headerOf: (ByteArray) -> Long = { AetherHostState.layoutStreamFrameHeader(it) },
) : Closeable {
  private var buf = ByteArray(16 * 1024)
  private var len = 0
  private var eof = false

  /**
   * The next frame, or null at the end of the stream. Blocking. Throws [IOException] for a
   * malformed stream or one that ends inside a frame.
   */
  fun nextFrame(): ByteArray? {
    while (true) {
      if (len > 0) {
        val header = headerOf(buf.copyOf(minOf(len, 10)))
        if (header == -2L) throw IOException("Malformed layout stream frame")
        if (header >= 0) {
          val headerLen = (header ushr 32).toInt()
          val payloadLen = (header and 0xffffffffL).toInt()
          val total = headerLen + payloadLen
          if (len >= total) {
            val frame = buf.copyOfRange(headerLen, total)
            System.arraycopy(buf, total, buf, 0, len - total)
            len -= total
            return frame
          }
          if (buf.size < total) buf = buf.copyOf(total)
        }
      }
      if (eof) {
        if (len == 0) return null
        throw IOException("Layout stream ended inside a frame")
      }
      if (len == buf.size) buf = buf.copyOf(buf.size * 2)
      val n = input.read(buf, len, buf.size - len)
      if (n < 0) eof = true else len += n
    }
  }

  override fun close() {
    runCatching { input.close() }
    onClose()
  }
}

/**
 * The streamed layouts whose shell was fetched but not yet applied, keyed by the shell's bytes: the
 * route path (fetch, then the router, then the canvas) and a lazy view's (fetch, then its
 * sub-viewport) both end in [applySerializedLayout], which claims the rest with the bytes it was
 * given.
 */
internal object LayoutStreams {
  private const val MAX_PENDING = 4
  private const val MAX_AGE_NS = 30_000_000_000L

  private class Pending(val shell: ByteArray, val reader: LayoutStreamReader, val atNs: Long)

  private val pending = ArrayList<Pending>()
  private val scope = CoroutineScope(SupervisorJob() + Dispatchers.IO)

  /** Holds [reader], the rest of the stream whose frame 0 is [shell], until [shell] is applied. */
  fun register(shell: ByteArray, reader: LayoutStreamReader) {
    val dropped = ArrayList<LayoutStreamReader>()
    synchronized(pending) {
      val now = System.nanoTime()
      pending.removeAll { p -> (now - p.atNs > MAX_AGE_NS).also { if (it) dropped += p.reader } }
      pending += Pending(shell, reader, now)
      while (pending.size > MAX_PENDING) dropped += pending.removeAt(0).reader
    }
    dropped.forEach { it.close() }
  }

  /** The rest of the stream whose frame 0 is [applied], if one waits. */
  fun claim(applied: ByteArray): LayoutStreamReader? =
    synchronized(pending) {
      if (pending.isEmpty()) return null
      val i = pending.indexOfFirst { it.shell.contentEquals(applied) }
      if (i < 0) null else pending.removeAt(i).reader
    }

  /**
   * Applies the rest of [reader]'s stream to [viewportState], frame by frame on the main thread
   * (where the suspension sources register too), until the stream ends or the viewport shows
   * another layout.
   */
  fun drain(reader: LayoutStreamReader, viewportState: AetherHostState) {
    val handle = viewportState.getRawHandleOrZero()
    if (handle == 0L) {
      reader.close()
      return
    }
    val generation = UpbTreeBridge.nativeTreeGeneration(handle)
    scope.launch {
      try {
        while (true) {
          val frame = reader.nextFrame() ?: break
          val applied =
            withContext(Dispatchers.Main) {
              if (
                viewportState.getRawHandleOrZero() != handle ||
                  UpbTreeBridge.nativeTreeGeneration(handle) != generation
              ) {
                false
              } else {
                viewportState.applyTreePatches(frame)
                viewportState.suspenseSeedEpoch.intValue++
                true
              }
            }
          if (!applied) break
        }
      } catch (e: IOException) {
        // The suspenses not yet delivered keep their FALLBACK, as on the web.
        Log.w("Layout stream stopped: ${e.message}")
      } finally {
        reader.close()
      }
    }
  }
}

/**
 * Reads frame 0 of a streamed layout response from [input] and registers the rest with
 * [LayoutStreams] under the bytes [complete] makes of it (the bytes that will be applied, by
 * [applySerializedLayout], which then applies the rest to the same viewport). Returns those bytes,
 * or null when the stream has no frame or [complete] refuses it. Blocking.
 */
fun readLayoutStreamShell(
  input: InputStream,
  onClose: () -> Unit,
  complete: (ByteArray) -> ByteArray? = { it },
): ByteArray? {
  val reader = LayoutStreamReader(input, onClose)
  val shell =
    try {
      reader.nextFrame()
    } catch (e: IOException) {
      reader.close()
      throw e
    }
  val bytes = shell?.let(complete)
  if (bytes == null) {
    reader.close()
    return null
  }
  LayoutStreams.register(bytes, reader)
  return bytes
}
