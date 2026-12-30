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

import android.content.Context
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.io.OutputStream
import java.security.SecureRandom
import java.util.Base64
import java.util.Locale
import java.util.UUID
import java.util.WeakHashMap

/** Lightweight metadata returned to Boa scripts for a host-owned binary blob. */
data class BlobHandle(
  val blobId: String,
  val mimeType: String,
  val byteLength: Long,
  val name: String = "",
)

/** Ownership attributes scoping a blob inside a [StateStore]. */
data class BlobOwner(
  val isTrusted: Boolean = true,
  val isMcpGuest: Boolean = false,
  val sessionOrigin: String? = null,
)

/** Thrown when a blob exceeds the store byte budget, count cap, or per-request `maxBytes`. */
class BlobBudgetExceededException(message: String) : IOException(message)

/**
 * Session-scoped registry of opaque binary blobs keyed by owning [StateStore].
 *
 * Small blobs (`<= 512 KiB`) stay in memory; larger blobs spill to temp files under the app's
 * private cache directory (`aether_blobs/`). All blobs and temp files are released on [release]
 * and automatically on [StateStore.close] via [releaseAll].
 */
object AetherBlobRegistry {
  const val DEFAULT_MAX_STORE_BYTES: Long = 128L * 1024L * 1024L
  const val MAX_BLOB_COUNT: Int = 512
  const val DEFAULT_FETCH_MAX_BYTES: Long = 32L * 1024L * 1024L
  const val TEMP_FILE_THRESHOLD_BYTES: Int = 512 * 1024
  const val MAX_MIME_BYTES: Int = 256
  const val MAX_NAME_BYTES: Int = 255
  const val MAX_MULTIPART_PARTS: Int = 64
  const val MAX_MULTIPART_NAME_BYTES: Int = 256
  const val MAX_SUBSTITUTIONS: Int = 16
  const val MAX_SUB_KEY_BYTES: Int = 128
  const val MAX_SUB_OCCURRENCES: Int = 64
  const val MAX_EXPANDED_BODY_BYTES: Long = 128L * 1024L * 1024L
  const val URL_PREFIX: String = "aether-blob://"

  private const val CACHE_DIR_NAME = "aether_blobs"
  private const val BASE64_CHUNK_BYTES = 48 * 1024 // divisible by 3 (no mid-stream padding)

  private val SAFE_IMAGE_MIMES =
    setOf("image/png", "image/jpeg", "image/jpg", "image/gif", "image/webp", "image/avif")

  private val rng = SecureRandom()
  private val lock = Any()
  private val buckets = WeakHashMap<StateStore, StoreBucket>()

  private class StoreBucket {
    var maxBytes: Long = DEFAULT_MAX_STORE_BYTES
    var totalBytes: Long = 0L
    val entries = HashMap<String, BlobEntry>()
  }

  private class BlobEntry(
    val handle: BlobHandle,
    val owner: BlobOwner,
    val bytes: ByteArray?,
    val file: File?,
  )

  /** Configures the maximum total bytes retained for [store] (default 128 MiB). */
  fun setMaxStoreBytes(store: StateStore, maxBytes: Long) {
    require(maxBytes >= 0L) { "maxBytes must be non-negative" }
    synchronized(lock) {
      val b = buckets.getOrPut(store) { StoreBucket() }
      b.maxBytes = maxBytes
    }
  }

  /** Returns the remaining byte budget for [store]. */
  fun remainingBytes(store: StateStore): Long =
    synchronized(lock) {
      val b = buckets[store] ?: return DEFAULT_MAX_STORE_BYTES
      (b.maxBytes - b.totalBytes).coerceAtLeast(0L)
    }

  /** Validates canonical `blob_<lowercase-uuid>` syntax before lookup. */
  fun isValidBlobId(id: String): Boolean {
    if (id.length != 41 || !id.startsWith("blob_")) return false
    for (i in 0 until 36) {
      val c = id[i + 5]
      if (i == 8 || i == 13 || i == 18 || i == 23) {
        if (c != '-') return false
      } else if (c !in '0'..'9' && c !in 'a'..'f') {
        return false
      }
    }
    return true
  }

  internal fun extractBlobIdFromUrl(url: String): String? {
    if (!url.startsWith(URL_PREFIX)) return null
    val id = url.substring(URL_PREFIX.length)
    return if (isValidBlobId(id)) id else null
  }

  internal fun isSafeImageMime(mimeType: String): Boolean =
    SAFE_IMAGE_MIMES.contains(mimeType.trim().lowercase(Locale.ROOT))

  internal fun sanitizeMimeType(raw: String?): String {
    if (raw.isNullOrBlank()) return "application/octet-stream"
    val base = raw.substringBefore(';').trim().lowercase(Locale.ROOT)
    if (base.isEmpty() || base.length > MAX_MIME_BYTES) return "application/octet-stream"
    val slash = base.indexOf('/')
    if (slash <= 0 || slash == base.length - 1 || base.indexOf('/', slash + 1) >= 0) {
      return "application/octet-stream"
    }
    for (c in base) {
      val ok =
        c in 'a'..'z' || c in '0'..'9' || c == '/' || c == '-' || c == '.' || c == '+' || c == '_'
      if (!ok) return "application/octet-stream"
    }
    return base
  }

  internal fun sanitizeName(raw: String?): String {
    if (raw.isNullOrEmpty()) return ""
    val sb = StringBuilder()
    var utf8Len = 0
    var lastDot = false
    var i = 0
    while (i < raw.length) {
      val cp = raw.codePointAt(i)
      i += Character.charCount(cp)
      if (
        cp <= 0x1F ||
          cp == 0x7F ||
          cp == '/'.code ||
          cp == '\\'.code ||
          cp == '"'.code ||
          (cp in 0xD800..0xDFFF)
      ) {
        lastDot = false
        continue
      }
      if (cp == '.'.code && lastDot) continue
      val cpBytes =
        when {
          cp <= 0x7F -> 1
          cp <= 0x7FF -> 2
          cp <= 0xFFFF -> 3
          else -> 4
        }
      if (utf8Len + cpBytes > MAX_NAME_BYTES) break
      sb.appendCodePoint(cp)
      utf8Len += cpBytes
      lastDot = cp == '.'.code
    }
    return sb.toString().trim('.').trim()
  }

  internal fun isValidMultipartName(raw: String): Boolean =
    raw.isNotEmpty() &&
      raw.toByteArray(Charsets.UTF_8).size <= MAX_MULTIPART_NAME_BYTES &&
      raw.all { it.code in 0x20..0x7E && it != '"' && it != '\\' }

  internal fun generateMultipartBoundary(): String {
    val bytes = ByteArray(16)
    rng.nextBytes(bytes)
    val sb = StringBuilder("----AetherBlob")
    for (b in bytes) {
      sb.append(String.format(Locale.ROOT, "%02x", b))
    }
    return sb.toString()
  }

  internal fun guessMimeFromName(name: String): String {
    val ext = name.substringAfterLast('.', "").lowercase(Locale.ROOT)
    return when (ext) {
      "png" -> "image/png"
      "jpg", "jpeg" -> "image/jpeg"
      "gif" -> "image/gif"
      "webp" -> "image/webp"
      "avif" -> "image/avif"
      "svg" -> "image/svg+xml"
      "pdf" -> "application/pdf"
      "json" -> "application/json"
      "txt", "md", "csv" -> "text/plain"
      "glb" -> "model/gltf-binary"
      "gltf" -> "model/gltf+json"
      "mp3" -> "audio/mpeg"
      "wav" -> "audio/wav"
      "mp4" -> "video/mp4"
      else -> "application/octet-stream"
    }
  }

  private fun generateBlobId(): String =
    "blob_${UUID.randomUUID().toString().lowercase(Locale.ROOT)}"

  private fun createTempFile(context: Context?, blobId: String): File {
    val base = context?.applicationContext?.cacheDir
      ?: context?.cacheDir
      ?: File(System.getProperty("java.io.tmpdir") ?: "/tmp")
    val dir = File(base, CACHE_DIR_NAME)
    if (!dir.exists()) dir.mkdirs()
    return File(dir, "$blobId.bin")
  }

  /** Registers an in-memory [ByteArray] for [store] and returns its opaque [BlobHandle]. */
  fun register(
    store: StateStore,
    data: ByteArray,
    mimeType: String = "application/octet-stream",
    name: String = "",
    context: Context? = null,
    owner: BlobOwner = BlobOwner(),
  ): BlobHandle {
    val blobId = generateBlobId()
    val cleanMime = sanitizeMimeType(mimeType)
    val cleanName = sanitizeName(name)
    val size = data.size.toLong()
    synchronized(lock) {
      val b = buckets[store]
      val max = b?.maxBytes ?: DEFAULT_MAX_STORE_BYTES
      val used = b?.totalBytes ?: 0L
      val count = b?.entries?.size ?: 0
      if (count >= MAX_BLOB_COUNT) {
        throw BlobBudgetExceededException("Blob count exceeds limit ($MAX_BLOB_COUNT)")
      }
      if (used + size > max) {
        throw BlobBudgetExceededException("Blob exceeds session budget ($max bytes)")
      }
    }
    var tempFile: File? = null
    val storedBytes: ByteArray?
    if (data.size > TEMP_FILE_THRESHOLD_BYTES) {
      val f = createTempFile(context, blobId)
      try {
        FileOutputStream(f).use { it.write(data) }
      } catch (e: Exception) {
        f.delete()
        throw IOException("Failed to write blob temp file", e)
      }
      tempFile = f
      storedBytes = null
    } else {
      storedBytes = data.copyOf()
    }
    val handle = BlobHandle(blobId, cleanMime, size, cleanName)
    return commit(store, BlobEntry(handle, owner, storedBytes, tempFile))
  }

  /** Copies [sourceFile] into [store]'s blob registry and returns its [BlobHandle]. */
  fun registerFile(
    store: StateStore,
    sourceFile: File,
    mimeType: String = "application/octet-stream",
    name: String = sourceFile.name,
    context: Context? = null,
    owner: BlobOwner = BlobOwner(),
  ): BlobHandle {
    val maxBytes = remainingBytes(store).coerceAtMost(DEFAULT_MAX_STORE_BYTES)
    val resolvedMime =
      if (mimeType.isBlank() || mimeType == "application/octet-stream") guessMimeFromName(name)
      else mimeType
    return FileInputStream(sourceFile).use { input ->
      registerStream(
        store = store,
        input = input,
        maxBytes = maxBytes,
        mimeType = resolvedMime,
        name = name,
        context = context,
        owner = owner,
      )
    }
  }

  /** Streams [input] into memory (or a private temp file past 512 KiB), enforcing [maxBytes] and budget. */
  fun registerStream(
    store: StateStore,
    input: InputStream,
    maxBytes: Long,
    mimeType: String = "application/octet-stream",
    name: String = "",
    context: Context? = null,
    owner: BlobOwner = BlobOwner(),
    limitLabel: String = "maxBytes",
    onChunkCheck: (() -> Unit)? = null,
  ): BlobHandle {
    val blobId = generateBlobId()
    val cleanMime = sanitizeMimeType(mimeType)
    val cleanName = sanitizeName(name)
    synchronized(lock) {
      val b = buckets[store]
      if ((b?.entries?.size ?: 0) >= MAX_BLOB_COUNT) {
        throw BlobBudgetExceededException("Blob count exceeds limit ($MAX_BLOB_COUNT)")
      }
      val max = b?.maxBytes ?: DEFAULT_MAX_STORE_BYTES
      val used = b?.totalBytes ?: 0L
      if (used > max) {
        throw BlobBudgetExceededException("Blob exceeds session budget ($max bytes)")
      }
    }
    var mem: ByteArrayOutputStream? = ByteArrayOutputStream()
    var tempFile: File? = null
    var fileOut: FileOutputStream? = null
    var total = 0L
    val buf = ByteArray(16 * 1024)
    try {
      while (true) {
        onChunkCheck?.invoke()
        val n = input.read(buf)
        if (n < 0) break
        if (n == 0) continue
        total += n.toLong()
        if (total > maxBytes) {
          throw BlobBudgetExceededException("Response exceeds $limitLabel ($maxBytes bytes)")
        }
        val currentMem = mem
        if (currentMem != null) {
          if (currentMem.size() + n > TEMP_FILE_THRESHOLD_BYTES) {
            val f = createTempFile(context, blobId)
            val fos = FileOutputStream(f)
            tempFile = f
            fileOut = fos
            fos.write(currentMem.toByteArray())
            fos.write(buf, 0, n)
            mem = null
          } else {
            currentMem.write(buf, 0, n)
          }
        } else {
          fileOut!!.write(buf, 0, n)
        }
      }
      fileOut?.close()
      fileOut = null
    } catch (e: Throwable) {
      try {
        fileOut?.close()
      } catch (_: Exception) {}
      tempFile?.delete()
      throw e
    }
    val handle = BlobHandle(blobId, cleanMime, total, cleanName)
    return commit(store, BlobEntry(handle, owner, mem?.toByteArray(), tempFile))
  }

  private fun commit(store: StateStore, entry: BlobEntry): BlobHandle {
    val size = entry.handle.byteLength
    val error: String? =
      synchronized(lock) {
        val b = buckets.getOrPut(store) { StoreBucket() }
        when {
          b.entries.size >= MAX_BLOB_COUNT -> "Blob count exceeds limit ($MAX_BLOB_COUNT)"
          b.totalBytes + size > b.maxBytes ->
            "Blob exceeds session budget (${b.maxBytes} bytes)"
          else -> {
            b.entries[entry.handle.blobId] = entry
            b.totalBytes += size
            null
          }
        }
      }
    if (error != null) {
      entry.file?.delete()
      throw BlobBudgetExceededException(error)
    }
    return entry.handle
  }

  /** Returns metadata for [blobId] if valid and owned by [store] + [owner], else null. */
  fun stat(store: StateStore, blobId: String, owner: BlobOwner = BlobOwner()): BlobHandle? {
    if (!isValidBlobId(blobId)) return null
    synchronized(lock) {
      val entry = buckets[store]?.entries?.get(blobId) ?: return null
      return if (entry.owner == owner) entry.handle else null
    }
  }

  /** Reads the full bytes of [blobId] if valid and owned by [store] + [owner], else null. */
  fun read(store: StateStore, blobId: String, owner: BlobOwner = BlobOwner()): ByteArray? {
    if (!isValidBlobId(blobId)) return null
    val entry =
      synchronized(lock) {
        val e = buckets[store]?.entries?.get(blobId) ?: return null
        if (e.owner != owner) return null
        e
      }
    return entry.bytes?.copyOf()
      ?: entry.file?.let { f -> if (f.exists()) f.readBytes() else null }
  }

  internal fun openInputStream(
    store: StateStore,
    blobId: String,
    owner: BlobOwner = BlobOwner(),
  ): Pair<BlobHandle, InputStream>? {
    if (!isValidBlobId(blobId)) return null
    val entry =
      synchronized(lock) {
        val e = buckets[store]?.entries?.get(blobId) ?: return null
        if (e.owner != owner) return null
        e
      }
    val stream: InputStream =
      entry.bytes?.let { ByteArrayInputStream(it) }
        ?: entry.file?.let { f ->
          if (!f.exists()) return null
          FileInputStream(f)
        }
        ?: return null
    return entry.handle to stream
  }

  /** Releases [blobId] if owned by [store] + [owner] and deletes any backing temp file. */
  fun release(store: StateStore, blobId: String, owner: BlobOwner = BlobOwner()): Boolean {
    if (!isValidBlobId(blobId)) return false
    val removed =
      synchronized(lock) {
        val b = buckets[store] ?: return false
        val existing = b.entries[blobId] ?: return false
        if (existing.owner != owner) return false
        b.entries.remove(blobId)
        b.totalBytes = (b.totalBytes - existing.handle.byteLength).coerceAtLeast(0L)
        if (b.entries.isEmpty() && b.maxBytes == DEFAULT_MAX_STORE_BYTES) {
          buckets.remove(store)
        }
        existing
      }
    removed.file?.delete()
    return true
  }

  /** Releases all blobs owned by [store] and deletes all backing temp files. */
  fun releaseAll(store: StateStore) {
    val removed = synchronized(lock) { buckets.remove(store)?.entries?.values?.toList().orEmpty() }
    for (entry in removed) {
      entry.file?.delete()
    }
  }

  internal fun backingFileForTesting(store: StateStore, blobId: String): File? =
    synchronized(lock) { buckets[store]?.entries?.get(blobId)?.file }

  private fun jsonEscape(s: String): String {
    val sb = StringBuilder(s.length + 2)
    sb.append('"')
    for (c in s) {
      when (c) {
        '"' -> sb.append("\\\"")
        '\\' -> sb.append("\\\\")
        '\b' -> sb.append("\\b")
        '\u000C' -> sb.append("\\f")
        '\n' -> sb.append("\\n")
        '\r' -> sb.append("\\r")
        '\t' -> sb.append("\\t")
        else ->
          if (c.code < 0x20) sb.append(String.format(Locale.ROOT, "\\u%04x", c.code))
          else sb.append(c)
      }
    }
    sb.append('"')
    return sb.toString()
  }

  internal fun handleToJson(h: BlobHandle): String {
    val sb = StringBuilder(128)
    sb.append("{\"blobId\":").append(jsonEscape(h.blobId))
    sb.append(",\"mimeType\":").append(jsonEscape(h.mimeType))
    sb.append(",\"byteLength\":").append(h.byteLength)
    if (h.name.isNotEmpty()) {
      sb.append(",\"name\":").append(jsonEscape(h.name))
    }
    sb.append('}')
    return sb.toString()
  }

  internal fun handlesToJson(handles: List<BlobHandle>): String {
    val sb = StringBuilder("[")
    for (i in handles.indices) {
      if (i > 0) sb.append(',')
      sb.append(handleToJson(handles[i]))
    }
    sb.append(']')
    return sb.toString()
  }

  internal sealed class BodySegment {
    class Literal(val bytes: ByteArray, val offset: Int, val length: Int) : BodySegment()

    class Blob(val blobId: String, val base64: Boolean) : BodySegment()
  }

  internal class PlannedSubstitution(
    val segments: List<BodySegment>,
    val totalBytes: Long,
  )

  internal fun planSubstitutions(
    template: ByteArray,
    subs: List<ClientBlobSubstitution>,
    store: StateStore,
    owner: BlobOwner,
  ): PlannedSubstitution {
    if (subs.size > MAX_SUBSTITUTIONS) {
      throw IllegalArgumentException(
        "fetch: bodyBlobSubstitutions exceeds maximum of $MAX_SUBSTITUTIONS entries"
      )
    }
    data class ResolvedKey(
      val keyBytes: ByteArray,
      val blobId: String,
      val base64: Boolean,
      val expandedLen: Long,
    )
    val resolved = ArrayList<ResolvedKey>(subs.size)
    val seen = HashSet<String>()
    for (sub in subs) {
      val key = sub.placeholder
      if (key.isEmpty() || key.length > MAX_SUB_KEY_BYTES || !SecureStorageRegistry.isPrintableAscii(key)) {
        throw IllegalArgumentException(
          "fetch: bodyBlobSubstitutions placeholder key must be 1..128 printable ASCII characters"
        )
      }
      if (!seen.add(key)) {
        throw IllegalArgumentException("fetch: duplicate bodyBlobSubstitutions key '$key'")
      }
      if (!isValidBlobId(sub.blobId)) {
        throw IllegalArgumentException("fetch: bodyBlobSubstitutions blobId is invalid")
      }
      val base64 =
        when (sub.encoding) {
          "base64" -> true
          "utf8" -> false
          else ->
            throw IllegalArgumentException(
              "fetch: bodyBlobSubstitutions encoding must be 'base64' or 'utf8'"
            )
        }
      val handle =
        stat(store, sub.blobId, owner)
          ?: throw IllegalArgumentException("fetch: blob '${sub.blobId}' was not found")
      val expLen = if (base64) ((handle.byteLength + 2L) / 3L) * 4L else handle.byteLength
      resolved.add(ResolvedKey(key.toByteArray(Charsets.UTF_8), sub.blobId, base64, expLen))
    }
    resolved.sortByDescending { it.keyBytes.size }

    val segments = ArrayList<BodySegment>()
    var pos = 0
    var litStart = 0
    var occurrences = 0
    var totalBytes = 0L
    while (pos < template.size) {
      var matched: ResolvedKey? = null
      for (rk in resolved) {
        val kb = rk.keyBytes
        if (pos + kb.size <= template.size) {
          var eq = true
          for (j in kb.indices) {
            if (template[pos + j] != kb[j]) {
              eq = false
              break
            }
          }
          if (eq) {
            matched = rk
            break
          }
        }
      }
      if (matched != null) {
        occurrences += 1
        if (occurrences > MAX_SUB_OCCURRENCES) {
          throw IllegalArgumentException(
            "fetch: bodyBlobSubstitutions exceeds maximum of $MAX_SUB_OCCURRENCES occurrences"
          )
        }
        if (pos > litStart) {
          val len = pos - litStart
          totalBytes += len.toLong()
          segments.add(BodySegment.Literal(template, litStart, len))
        }
        totalBytes += matched.expandedLen
        if (totalBytes > MAX_EXPANDED_BODY_BYTES) {
          throw BlobBudgetExceededException(
            "fetch: expanded body exceeds maximum of $MAX_EXPANDED_BODY_BYTES bytes"
          )
        }
        segments.add(BodySegment.Blob(matched.blobId, matched.base64))
        pos += matched.keyBytes.size
        litStart = pos
      } else {
        pos += 1
      }
    }
    if (litStart < template.size) {
      val len = template.size - litStart
      totalBytes += len.toLong()
      if (totalBytes > MAX_EXPANDED_BODY_BYTES) {
        throw BlobBudgetExceededException(
          "fetch: expanded body exceeds maximum of $MAX_EXPANDED_BODY_BYTES bytes"
        )
      }
      segments.add(BodySegment.Literal(template, litStart, len))
    }
    return PlannedSubstitution(segments, totalBytes)
  }

  internal fun writeBase64Stream(input: InputStream, output: OutputStream) {
    val encoder = Base64.getEncoder()
    val buf = ByteArray(BASE64_CHUNK_BYTES)
    var filled = 0
    while (true) {
      val n = input.read(buf, filled, buf.size - filled)
      if (n < 0) break
      filled += n
      if (filled == buf.size) {
        output.write(encoder.encode(buf))
        filled = 0
      }
    }
    if (filled > 0) {
      output.write(encoder.encode(buf.copyOf(filled)))
    }
  }
}
