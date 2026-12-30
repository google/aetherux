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

import android.content.ClipData
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.util.Base64
import androidx.core.content.FileProvider
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.util.UUID
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

private const val SHARE_CACHE_DIR = "aether_share"
private const val SHARE_CACHE_MAX_AGE_MS = 60L * 60L * 1000L
private const val SHARE_CACHE_MAX_BYTES = 50L * 1024L * 1024L
private const val MAX_SHARE_FILES_TRUSTED = 16
private const val MAX_SHARE_FILES_UNTRUSTED = 4
private const val MAX_SHARE_BYTES_TRUSTED = 50 * 1024 * 1024
private const val MAX_SHARE_BYTES_UNTRUSTED = 4 * 1024 * 1024

private val SHARE_MIME_EXTENSIONS =
  mapOf(
    "image/png" to ".png",
    "image/jpeg" to ".jpg",
    "image/jpg" to ".jpg",
    "image/gif" to ".gif",
    "image/webp" to ".webp",
    "image/avif" to ".avif",
    "image/svg+xml" to ".svg",
    "image/heic" to ".heic",
    "application/pdf" to ".pdf",
    "text/csv" to ".csv",
    "text/plain" to ".txt",
    "application/json" to ".json",
    "text/html" to ".html",
    "audio/mpeg" to ".mp3",
    "video/mp4" to ".mp4",
    "application/zip" to ".zip",
  )

internal data class ResolvedShareFileSpec(
  val filename: String,
  val mimeType: String,
  val dataBytes: ByteArray,
  val dataString: String,
  val url: String,
  val blobId: String = "",
)

private data class MaterializedShareFile(
  val filename: String,
  val mimeType: String,
  val uri: Uri,
)

internal fun sanitizeShareFilename(
  raw: String,
  mimeType: String,
  used: MutableSet<String>,
): String {
  val segments = raw.split('/', '\\').filter { it.isNotEmpty() }
  var base = segments.lastOrNull().orEmpty()
  base =
    buildString(base.length) {
        for (ch in base) {
          val code = ch.code
          if (code < 0x20 || code == 0x7F) continue
          if (ch in ":*?\"<>|") continue
          append(ch)
        }
      }
      .trim { it.isWhitespace() || it == '.' }
  val ext = SHARE_MIME_EXTENSIONS[mimeType.substringBefore(';').trim().lowercase()].orEmpty()
  if (base.isEmpty()) {
    base = "file$ext"
  } else if (!base.contains('.') && ext.isNotEmpty()) {
    base = "$base$ext"
  }
  if (base.length > 120) {
    val dot = base.lastIndexOf('.')
    base =
      if (dot > 0 && base.length - dot <= 12) {
        val e = base.substring(dot)
        base.substring(0, 120 - e.length) + e
      } else {
        base.substring(0, 120)
      }
  }
  var candidate = base
  var n = 2
  while (!used.add(candidate.lowercase())) {
    val dot = base.lastIndexOf('.')
    candidate =
      if (dot > 0) "${base.substring(0, dot)}_${n}${base.substring(dot)}" else "${base}_${n}"
    n++
  }
  return candidate
}

private fun percentDecodeUtf8(input: String): ByteArray {
  val bytes = input.toByteArray(Charsets.UTF_8)
  val out = ByteArrayOutputStream(bytes.size)
  var i = 0
  while (i < bytes.size) {
    if (bytes[i].toInt() == '%'.code && i + 2 < bytes.size) {
      val hi = Character.digit(bytes[i + 1].toInt(), 16)
      val lo = Character.digit(bytes[i + 2].toInt(), 16)
      if (hi >= 0 && lo >= 0) {
        out.write((hi shl 4) or lo)
        i += 3
        continue
      }
    }
    out.write(bytes[i].toInt())
    i++
  }
  return out.toByteArray()
}

internal fun decodeShareDataString(raw: String, maxBytes: Int): Pair<ByteArray, String?>? {
  val trimmed = raw.trim()
  if (trimmed.isEmpty()) return null
  if (trimmed.length > maxBytes.toLong().coerceAtMost(Int.MAX_VALUE / 2L) * 2L + 256L) return null
  val decoded: ByteArray
  var inferredMime: String? = null
  if (trimmed.startsWith("data:", ignoreCase = true)) {
    val comma = trimmed.indexOf(',')
    if (comma < 0) return null
    val meta = trimmed.substring(5, comma)
    val payload = trimmed.substring(comma + 1)
    var isBase64 = false
    meta.split(';').forEachIndexed { idx, part ->
      val p = part.trim()
      if (idx == 0 && p.contains('/')) inferredMime = p
      else if (p.equals("base64", ignoreCase = true)) isBase64 = true
    }
    decoded =
      if (isBase64) decodeBase64Flexible(payload) ?: return null
      else percentDecodeUtf8(payload)
  } else {
    decoded = decodeBase64Flexible(trimmed) ?: return null
  }
  if (decoded.size > maxBytes) return null
  return decoded to inferredMime
}

private fun decodeBase64Flexible(raw: String): ByteArray? {
  val cleaned =
    buildString(raw.length) {
      for (ch in raw) {
        if (!ch.isWhitespace()) {
          append(
            when (ch) {
              '-' -> '+'
              '_' -> '/'
              else -> ch
            }
          )
        }
      }
    }
  if (cleaned.isEmpty()) return ByteArray(0)
  if (cleaned.length % 4 == 1) return null
  val padded =
    when (cleaned.length % 4) {
      2 -> "$cleaned=="
      3 -> "$cleaned="
      else -> cleaned
    }
  return runCatching { Base64.decode(padded, Base64.DEFAULT) }.getOrNull()
}

private fun readBytesCapped(stream: InputStream, maxBytes: Int): ByteArray? {
  val out = ByteArrayOutputStream()
  val buf = ByteArray(8192)
  var total = 0
  while (true) {
    val n = stream.read(buf)
    if (n <= 0) break
    total += n
    if (total > maxBytes) return null
    out.write(buf, 0, n)
  }
  return out.toByteArray()
}

private fun hasDisallowedShareUrlScheme(rawUrl: String): Boolean {
  val trimmed = rawUrl.trim()
  val colon = trimmed.indexOf(':')
  if (colon <= 0) return false
  val scheme = trimmed.substring(0, colon)
  if (!scheme.first().isLetter() || !scheme.all { it.isLetterOrDigit() || it in "+.-" }) {
    return false
  }
  val lower = scheme.lowercase()
  return lower != "http" && lower != "https"
}

private fun fetchShareFileBytes(
  rawUrl: String,
  maxBytes: Int,
  trusted: Boolean,
  isGuest: Boolean,
  isolatedSession: Boolean,
  baseUrl: String?,
  viewportState: AetherHostState?,
  stateStore: StateStore,
): Pair<ByteArray, String?>? {
  val trimmed = rawUrl.trim()
  if (trimmed.isEmpty()) return null
  if (trimmed.startsWith("data:", ignoreCase = true)) {
    return decodeShareDataString(trimmed, maxBytes)
  }
  if (hasDisallowedShareUrlScheme(trimmed)) {
    Log.w("Blocked share file URL with disallowed scheme")
    return null
  }
  val targetUrl = RuntimeEnv.resolve(trimmed, baseUrl) ?: return null
  val rpcAllowed =
    if (!isGuest && viewportState == null) trusted
    else McpAppGuestRegistry.isOutboundRpcAllowed(trimmed, targetUrl, viewportState, stateStore)
  if (!rpcAllowed) {
    Log.w("Blocked share file URL fetch by route policy")
    return null
  }
  if (isInsecureUntrustedRequest(targetUrl, trusted && !isGuest)) {
    Log.w("Untrusted route blocked from plain-http share file fetch")
    return null
  }
  var connection: HttpURLConnection? = null
  return try {
    connection =
      Auth.openAuthorized(
        url = targetUrl,
        kind = AuthRequestKind.RESOURCE,
        appBaseUrl = RuntimeEnv.baseUrlOrNull(baseUrl),
        trusted = trusted,
        inSession = isolatedSession,
        open = {
          urlConnectionFactory(URL(targetUrl)).apply {
            requestMethod = "GET"
            connectTimeout = 5000
            readTimeout = 10000
            if (!trusted || isolatedSession) {
              useCaches = false
              instanceFollowRedirects = false
            }
            setRequestProperty("Accept", "*/*")
          }
        },
      )
    val code = connection.responseCode
    if (code !in 200..299) {
      Log.w("Share file GET failed with HTTP $code")
      return null
    }
    val contentLength = connection.contentLengthLong
    if (contentLength > maxBytes.toLong()) return null
    val bytes = connection.inputStream.use { readBytesCapped(it, maxBytes) } ?: return null
    val mime = connection.contentType?.substringBefore(';')?.trim()?.ifEmpty { null }
    bytes to mime
  } catch (e: Exception) {
    Log.w("Share file fetch failed: ${e.message}")
    null
  } finally {
    connection?.disconnect()
  }
}

internal fun cleanupShareCache(
  cacheRoot: File,
  nowMs: Long = System.currentTimeMillis(),
) {
  val entries = cacheRoot.listFiles() ?: return
  val surviving = mutableListOf<Pair<File, Long>>()
  for (entry in entries) {
    val age = nowMs - entry.lastModified()
    if (age > SHARE_CACHE_MAX_AGE_MS) {
      entry.deleteRecursively()
    } else {
      val size = entry.walkTopDown().filter { it.isFile }.sumOf { it.length() }
      surviving.add(entry to size)
    }
  }
  var total = surviving.sumOf { it.second }
  if (total > SHARE_CACHE_MAX_BYTES) {
    surviving.sortBy { it.first.lastModified() }
    for ((entry, size) in surviving) {
      if (total <= SHARE_CACHE_MAX_BYTES) break
      entry.deleteRecursively()
      total -= size
    }
  }
}

private fun commonMimeType(files: List<MaterializedShareFile>): String {
  val distinct = files.map { it.mimeType.substringBefore(';').trim().lowercase() }.distinct()
  if (distinct.size == 1 && distinct[0].isNotEmpty()) return distinct[0]
  val topTypes = distinct.map { it.substringBefore('/', "") }.distinct()
  if (topTypes.size == 1 && topTypes[0].isNotEmpty()) return "${topTypes[0]}/*"
  return "*/*"
}

internal fun dispatchShareFiles(
  context: Context,
  scope: CoroutineScope,
  title: String,
  text: String,
  url: String,
  dialogTitle: String,
  specs: List<ResolvedShareFileSpec>,
  trusted: Boolean,
  stateStore: StateStore,
  viewportState: AetherHostState?,
) {
  val isGuest = McpAppGuestRegistry.isGuest(stateStore)
  val isolatedSession = isGuest || viewportState?.sessionOrigin != null
  val baseUrl = viewportState?.serverBaseUrl?.ifEmpty { null }
  val maxFiles = if (trusted && !isGuest) MAX_SHARE_FILES_TRUSTED else MAX_SHARE_FILES_UNTRUSTED
  val maxTotalBytes =
    if (trusted && !isGuest) MAX_SHARE_BYTES_TRUSTED else MAX_SHARE_BYTES_UNTRUSTED
  val appContext = context.applicationContext ?: context
  val authority = "${appContext.packageName}.aether_share_provider"

  scope.launch(Dispatchers.IO) {
    try {
      val cacheRoot = File(appContext.cacheDir, SHARE_CACHE_DIR)
      cacheRoot.mkdirs()
      cleanupShareCache(cacheRoot)

      val runDir = File(cacheRoot, "${System.currentTimeMillis()}_${UUID.randomUUID()}")
      val usedNames = mutableSetOf<String>()
      val materialized = mutableListOf<MaterializedShareFile>()
      var totalBytes = 0

      for (spec in specs.take(maxFiles)) {
        val remaining = maxTotalBytes - totalBytes
        if (remaining <= 0) break
        val payload: Pair<ByteArray, String?>? =
          when {
            spec.blobId.isNotEmpty() -> {
              if (!trusted || isGuest) {
                Log.w("SecurityError: sharing blobs is only available on trusted routes")
                null
              } else {
                val owner =
                  BlobOwner(
                    isTrusted = trusted,
                    isMcpGuest = isGuest,
                    sessionOrigin = viewportState?.sessionOrigin,
                  )
                val opened = AetherBlobRegistry.openInputStream(stateStore, spec.blobId, owner)
                if (opened == null || opened.first.byteLength > remaining.toLong()) {
                  opened?.second?.close()
                  null
                } else {
                  val (handle, stream) = opened
                  val mimeType =
                    spec.mimeType.ifEmpty { handle.mimeType.ifEmpty { "application/octet-stream" } }
                  val safeName =
                    sanitizeShareFilename(
                      spec.filename.ifEmpty { handle.name },
                      mimeType,
                      usedNames,
                    )
                  if (!runDir.exists()) runDir.mkdirs()
                  val outFile = File(runDir, safeName)
                  try {
                    stream.use { input ->
                      java.io.FileOutputStream(outFile).use { output ->
                        val buf = ByteArray(16 * 1024)
                        var copied = 0L
                        while (true) {
                          val n = input.read(buf)
                          if (n < 0) break
                          copied += n.toLong()
                          if (copied > remaining.toLong()) {
                            throw java.io.IOException("Blob exceeds share limit")
                          }
                          output.write(buf, 0, n)
                        }
                        totalBytes += copied.toInt()
                      }
                    }
                    val uri = FileProvider.getUriForFile(appContext, authority, outFile)
                    materialized.add(MaterializedShareFile(safeName, mimeType, uri))
                  } catch (e: Exception) {
                    Log.w("Failed to stage shared blob '$safeName': ${e.message}")
                    outFile.delete()
                  }
                  continue
                }
              }
            }
            spec.dataBytes.isNotEmpty() ->
              if (spec.dataBytes.size <= remaining) spec.dataBytes to null else null
            spec.dataString.isNotEmpty() -> decodeShareDataString(spec.dataString, remaining)
            spec.url.isNotEmpty() ->
              fetchShareFileBytes(
                rawUrl = spec.url,
                maxBytes = remaining,
                trusted = trusted,
                isGuest = isGuest,
                isolatedSession = isolatedSession,
                baseUrl = baseUrl,
                viewportState = viewportState,
                stateStore = stateStore,
              )
            else -> null
          }
        if (payload == null) continue
        val (bytes, inferredMime) = payload
        val mimeType =
          spec.mimeType.ifEmpty { inferredMime ?: "application/octet-stream" }
        val safeName = sanitizeShareFilename(spec.filename, mimeType, usedNames)
        if (!runDir.exists()) runDir.mkdirs()
        val outFile = File(runDir, safeName)
        try {
          outFile.writeBytes(bytes)
          val uri = FileProvider.getUriForFile(appContext, authority, outFile)
          totalBytes += bytes.size
          materialized.add(MaterializedShareFile(safeName, mimeType, uri))
        } catch (e: Exception) {
          Log.w("Failed to stage share file '$safeName': ${e.message}")
          outFile.delete()
        }
      }

      val shareContent =
        when {
          url.isNotEmpty() && text.isNotEmpty() -> "$text\n$url"
          url.isNotEmpty() -> url
          else -> text
        }

      val intent: Intent? =
        when {
          materialized.size == 1 -> {
            val file = materialized[0]
            Intent(Intent.ACTION_SEND).apply {
              type = file.mimeType
              putExtra(Intent.EXTRA_STREAM, file.uri)
              clipData = ClipData.newRawUri(file.filename, file.uri)
              addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
              if (title.isNotEmpty()) putExtra(Intent.EXTRA_SUBJECT, title)
              if (shareContent.isNotEmpty()) putExtra(Intent.EXTRA_TEXT, shareContent)
            }
          }
          materialized.size > 1 -> {
            val uris = ArrayList<Uri>(materialized.size)
            var clip: ClipData? = null
            for (file in materialized) {
              uris.add(file.uri)
              if (clip == null) {
                clip = ClipData.newRawUri(file.filename, file.uri)
              } else {
                clip.addItem(ClipData.Item(file.uri))
              }
            }
            Intent(Intent.ACTION_SEND_MULTIPLE).apply {
              type = commonMimeType(materialized)
              putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
              clipData = clip
              addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
              if (title.isNotEmpty()) putExtra(Intent.EXTRA_SUBJECT, title)
              if (shareContent.isNotEmpty()) putExtra(Intent.EXTRA_TEXT, shareContent)
            }
          }
          shareContent.isNotEmpty() -> {
            Intent(Intent.ACTION_SEND).apply {
              type = "text/plain"
              putExtra(Intent.EXTRA_SUBJECT, title)
              putExtra(Intent.EXTRA_TEXT, shareContent)
            }
          }
          else -> null
        }

      if (intent == null) {
        if (runDir.exists()) runDir.deleteRecursively()
        return@launch
      }

      withContext(Dispatchers.Main) {
        try {
          val chooser =
            Intent.createChooser(intent, dialogTitle).apply {
              flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_GRANT_READ_URI_PERMISSION
            }
          context.startActivity(chooser)
        } catch (_: Exception) {}
      }
    } catch (e: Exception) {
      Log.w("Share files failed: ${e.message}")
    }
  }
}
