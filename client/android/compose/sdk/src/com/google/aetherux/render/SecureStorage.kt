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
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import java.io.IOException
import java.security.KeyStore
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** One secret stored via `Aether.secureStorage`, scoped to exact [allowedHosts]. */
data class SecureStorageEntry(val value: String, val allowedHosts: List<String>) {
  override fun toString(): String = "SecureStorageEntry(value=<redacted>, allowedHosts=$allowedHosts)"
}

/**
 * Storage backend for `Aether.secureStorage`. Defaults to [AndroidKeystoreSecureStorageBackend]
 * (AES-GCM in Android Keystore + private `SharedPreferences`). Tests and hosts without Keystore
 * may install [InMemorySecureStorageBackend] or a custom implementation on [SecureStorageRegistry].
 */
interface SecureStorageBackend {
  fun set(namespace: String, key: String, entry: SecureStorageEntry)

  fun get(namespace: String, key: String): SecureStorageEntry?

  fun has(namespace: String, key: String): Boolean

  fun remove(namespace: String, key: String)
}

/** In-memory [SecureStorageBackend] intended for unit tests and ephemeral hosts. */
class InMemorySecureStorageBackend : SecureStorageBackend {
  private val lock = Any()
  private val items = HashMap<String, SecureStorageEntry>()

  private fun slot(namespace: String, key: String): String =
    "${namespace.toByteArray(Charsets.UTF_8).size}:$namespace:$key"

  override fun set(namespace: String, key: String, entry: SecureStorageEntry) {
    synchronized(lock) { items[slot(namespace, key)] = entry }
  }

  override fun get(namespace: String, key: String): SecureStorageEntry? =
    synchronized(lock) { items[slot(namespace, key)] }

  override fun has(namespace: String, key: String): Boolean =
    synchronized(lock) { items.containsKey(slot(namespace, key)) }

  override fun remove(namespace: String, key: String) {
    synchronized(lock) { items.remove(slot(namespace, key)) }
  }
}

/**
 * Android Keystore (AES-256-GCM) backed [SecureStorageBackend] persisted in private
 * `SharedPreferences` (`aether_secure_storage`). Each ciphertext is bound to its `(namespace, key)`
 * slot via GCM AAD so entries cannot be swapped across origins or keys.
 */
class AndroidKeystoreSecureStorageBackend(context: Context) : SecureStorageBackend {
  private val appContext = context.applicationContext
  private val lock = Any()

  private fun slot(namespace: String, key: String): String =
    "${namespace.toByteArray(Charsets.UTF_8).size}:$namespace:$key"

  private fun getOrCreateKey(): SecretKey {
    val ks = KeyStore.getInstance(KEYSTORE_PROVIDER).apply { load(null) }
    val existing = ks.getEntry(KEY_ALIAS, null) as? KeyStore.SecretKeyEntry
    if (existing != null) return existing.secretKey
    val gen = KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, KEYSTORE_PROVIDER)
    val spec =
      KeyGenParameterSpec.Builder(
          KEY_ALIAS,
          KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT,
        )
        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
        .setKeySize(256)
        .setRandomizedEncryptionRequired(true)
        .build()
    gen.init(spec)
    return gen.generateKey()
  }

  override fun set(namespace: String, key: String, entry: SecureStorageEntry) {
    synchronized(lock) {
      val s = slot(namespace, key)
      val payload =
        Json.stringify(mapOf("v" to entry.value, "h" to entry.allowedHosts))
          .toByteArray(Charsets.UTF_8)
      val cipher = Cipher.getInstance(TRANSFORMATION)
      cipher.init(Cipher.ENCRYPT_MODE, getOrCreateKey())
      cipher.updateAAD(s.toByteArray(Charsets.UTF_8))
      val iv = cipher.iv
      val ct = cipher.doFinal(payload)
      val encoded =
        Base64.encodeToString(iv, Base64.NO_WRAP) + ":" + Base64.encodeToString(ct, Base64.NO_WRAP)
      val ok =
        appContext
          .getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
          .edit()
          .putString(s, encoded)
          .commit()
      if (!ok) throw IOException("Failed to persist secure storage entry")
    }
  }

  override fun get(namespace: String, key: String): SecureStorageEntry? {
    synchronized(lock) {
      val s = slot(namespace, key)
      val raw =
        appContext.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).getString(s, null)
          ?: return null
      val sep = raw.indexOf(':')
      if (sep <= 0 || sep + 1 >= raw.length) {
        throw IOException("Corrupt secure storage entry")
      }
      val iv = Base64.decode(raw.substring(0, sep), Base64.NO_WRAP)
      if (iv.size != 12) {
        throw IOException("Corrupt secure storage entry")
      }
      val ct = Base64.decode(raw.substring(sep + 1), Base64.NO_WRAP)
      val cipher = Cipher.getInstance(TRANSFORMATION)
      cipher.init(Cipher.DECRYPT_MODE, getOrCreateKey(), GCMParameterSpec(GCM_TAG_BITS, iv))
      cipher.updateAAD(s.toByteArray(Charsets.UTF_8))
      val plain = String(cipher.doFinal(ct), Charsets.UTF_8)
      return decodeEntry(plain)
    }
  }

  override fun has(namespace: String, key: String): Boolean =
    synchronized(lock) {
      appContext
        .getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        .contains(slot(namespace, key))
    }

  override fun remove(namespace: String, key: String) {
    synchronized(lock) {
      val ok =
        appContext
          .getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
          .edit()
          .remove(slot(namespace, key))
          .commit()
      if (!ok) throw IOException("Failed to remove secure storage entry")
    }
  }

  companion object {
    private const val KEYSTORE_PROVIDER = "AndroidKeyStore"
    private const val KEY_ALIAS = "aether_secure_storage_v1"
    private const val PREFS_NAME = "aether_secure_storage"
    private const val TRANSFORMATION = "AES/GCM/NoPadding"
    private const val GCM_TAG_BITS = 128

    internal fun decodeEntry(jsonText: String): SecureStorageEntry {
      val obj = Json.parseObject(jsonText) ?: throw IOException("Corrupt secure storage entry")
      val value = obj["v"] as? String ?: throw IOException("Corrupt secure storage entry")
      val rawHosts = obj["h"] as? List<*> ?: throw IOException("Corrupt secure storage entry")
      val hosts = ArrayList<String>(rawHosts.size)
      for (h in rawHosts) {
        val hs = h as? String ?: throw IOException("Corrupt secure storage entry")
        hosts.add(hs)
      }
      return SecureStorageEntry(value = value, allowedHosts = hosts)
    }
  }
}

/** Shared registry holding the active [SecureStorageBackend] and validation helpers. */
object SecureStorageRegistry {
  internal const val MAX_KEY_BYTES = 64
  internal const val MAX_VALUE_BYTES = 16 * 1024
  internal const val MAX_ALLOWED_HOSTS = 32
  internal const val MAX_HOST_BYTES = 253
  internal const val MAX_SECRET_HEADERS = 16
  internal const val MAX_HEADER_NAME_BYTES = 128
  internal const val MAX_PREFIX_BYTES = 128

  private val forbiddenSecretHeaders =
    setOf(
      "cookie",
      "host",
      "origin",
      "referer",
      "set-cookie",
      "set-cookie2",
      "connection",
      "content-length",
      "transfer-encoding",
      "keep-alive",
      "te",
      "trailer",
      "upgrade",
      "expect",
    )

  internal const val INVALID_KEY = "key must match ^[A-Za-z0-9._-]{1,64}\$"

  private val lock = Any()
  private val operationLock = Any()
  private var customBackend: SecureStorageBackend? = null
  private var defaultBackend: AndroidKeystoreSecureStorageBackend? = null

  /** Installs or clears a custom [SecureStorageBackend] (e.g., [InMemorySecureStorageBackend]). */
  var backend: SecureStorageBackend?
    get() = synchronized(lock) { customBackend }
    set(value) {
      synchronized(lock) { customBackend = value }
    }

  internal fun resolve(context: Context?): SecureStorageBackend {
    synchronized(lock) {
      customBackend?.let { return it }
      defaultBackend?.let { return it }
      val ctx =
        context
          ?: throw IllegalStateException(
            "Secure storage requires an Android Context or a custom SecureStorageBackend"
          )
      return AndroidKeystoreSecureStorageBackend(ctx).also { defaultBackend = it }
    }
  }

  /**
   * Runs one operation on the active backend. Operations never interleave, so a read followed by a
   * write in [block] is atomic with respect to `Aether.secureStorage`.
   */
  internal fun <T> serialized(context: Context?, block: (SecureStorageBackend) -> T): T {
    val active = resolve(context)
    return synchronized(operationLock) { block(active) }
  }

  /**
   * Stores [value] as the app's `Aether.secureStorage` secret [key] unless one exists, for a host
   * moving a secret out of storage of its own. Returns true when it was stored and false when the
   * key was already set (its value and hosts are kept), so in both cases the caller can delete the
   * old copy.
   *
   * Writes to the namespace of the host's own routes, never a `dev_host` session's. Blocks on the
   * Keystore and disk: call it off the main thread.
   *
   * @throws IllegalArgumentException if an argument breaks the rules of `Aether.secureStorage.set`.
   * @throws Exception if the key holds an entry that cannot be read. Keep the old copy then; remove
   *   the entry to migrate over it.
   */
  fun migrateIfAbsent(
    context: Context,
    key: String,
    value: String,
    allowedHosts: List<String>,
  ): Boolean {
    val entry = checkedEntry(key, value, allowedHosts)
    val ns = namespace(context, null)
    return serialized(context) { storage ->
      // Read, not `has`: an entry that cannot be decrypted (a restored backup without its Keystore
      // key) must not cost the caller the only good copy.
      if (storage.get(ns, key) != null) {
        false
      } else {
        storage.set(ns, key, entry)
        true
      }
    }
  }

  /**
   * Replaces the hosts the app's secret [key] may be sent to and keeps its value, for a host whose
   * user changed an API endpoint. Returns false when there is no such secret.
   *
   * Host code only, on purpose: a script that could do this could send a stored secret to a server
   * of its choosing. Confirm [allowedHosts] with the user or take them from trusted configuration,
   * never from script. Blocks on the Keystore and disk: call it off the main thread.
   *
   * @throws IllegalArgumentException if an argument breaks the rules of `Aether.secureStorage.set`.
   */
  fun rebindAllowedHosts(context: Context, key: String, allowedHosts: List<String>): Boolean {
    require(isValidKey(key)) { INVALID_KEY }
    val hosts = checkedHosts(allowedHosts)
    val ns = namespace(context, null)
    return serialized(context) { storage ->
      val entry = storage.get(ns, key)
      if (entry != null) storage.set(ns, key, entry.copy(allowedHosts = hosts))
      entry != null
    }
  }

  /** The entry for `set(key, value, { allowedHosts })`; throws [IllegalArgumentException]. */
  internal fun checkedEntry(
    key: String,
    value: String,
    allowedHosts: List<String>,
  ): SecureStorageEntry {
    require(isValidKey(key)) { INVALID_KEY }
    val valueBytes = value.toByteArray(Charsets.UTF_8).size
    require(valueBytes in 1..MAX_VALUE_BYTES) { "value must be 1 to $MAX_VALUE_BYTES bytes" }
    require(isPrintableAscii(value)) {
      "value must contain only printable ASCII characters (0x20-0x7E)"
    }
    return SecureStorageEntry(value = value, allowedHosts = checkedHosts(allowedHosts))
  }

  private fun checkedHosts(rawHosts: List<String>): List<String> {
    require(rawHosts.size in 1..MAX_ALLOWED_HOSTS) {
      "allowedHosts must contain 1 to $MAX_ALLOWED_HOSTS exact hostnames"
    }
    return rawHosts
      .map { raw ->
        requireNotNull(normalizeHost(raw)) {
          "allowedHosts entry must be an exact hostname without wildcards, schemes, paths, or ports"
        }
      }
      .distinct()
  }

  internal fun namespace(context: Context?, sessionOrigin: String?): String {
    val pkg = context?.packageName?.takeIf { it.isNotEmpty() } ?: "default"
    val originTag =
      if (sessionOrigin == null) "h:"
      else "s:${sessionOrigin.toByteArray(Charsets.UTF_8).size}:$sessionOrigin"
    return "${pkg.toByteArray(Charsets.UTF_8).size}:$pkg:$originTag"
  }

  internal fun isValidKey(key: String): Boolean {
    if (key.isEmpty() || key.length > MAX_KEY_BYTES) return false
    for (ch in key) {
      val ok =
        (ch in 'a'..'z') || (ch in 'A'..'Z') || (ch in '0'..'9') || ch == '.' || ch == '_' || ch == '-'
      if (!ok) return false
    }
    return true
  }

  internal fun isPrintableAscii(s: String): Boolean = s.all { it.code in 0x20..0x7E }

  internal fun redactSecrets(message: String, secrets: List<String>): String {
    if (secrets.isEmpty() || message.isEmpty()) return message
    var out = message
    for (s in secrets.asSequence().filter { it.isNotEmpty() }.sortedByDescending { it.length }) {
      if (out.contains(s)) {
        out = out.replace(s, "[REDACTED]")
      }
    }
    return out
  }

  /**
   * The form `Aether.secureStorage` compares hosts in: lowercase, with `[::1]` as `::1`. Null for
   * anything but an exact ASCII hostname (a wildcard, scheme, port, path, or non-ASCII character).
   */
  fun normalizeHost(raw: String): String? {
    if (raw.isEmpty() || raw.length > MAX_HOST_BYTES) return null
    for (ch in raw) {
      if (
        ch.code <= 0x20 ||
          ch.code >= 0x7f ||
          ch == '*' ||
          ch == '/' ||
          ch == '\\' ||
          ch == '?' ||
          ch == '#' ||
          ch == '@' ||
          ch == ';' ||
          ch == ',' ||
          ch == '%'
      ) {
        return null
      }
    }
    val lower = raw.lowercase()
    if (lower.startsWith('[') || lower.endsWith(']')) {
      if (!(lower.startsWith('[') && lower.endsWith(']'))) return null
      val inner = lower.substring(1, lower.length - 1)
      return if (inner == "::1") "::1" else null
    }
    if (lower == "::1") return "::1"
    if (lower.contains(':') || lower.contains('[') || lower.contains(']')) return null
    if (lower.startsWith('.') || lower.endsWith('.') || lower.contains("..")) return null
    for (ch in lower) {
      if (!((ch in 'a'..'z') || (ch in '0'..'9') || ch == '.' || ch == '-')) return null
    }
    return lower
  }

  internal fun isValidHeaderToken(name: String): Boolean {
    if (name.isEmpty() || name.length > MAX_HEADER_NAME_BYTES) return false
    for (ch in name) {
      val ok =
        (ch in 'a'..'z') ||
          (ch in 'A'..'Z') ||
          (ch in '0'..'9') ||
          ch in "!#$%&'*+-.^_`|~"
      if (!ok) return false
    }
    return true
  }

  internal fun isForbiddenSecretHeader(lower: String): Boolean =
    lower in forbiddenSecretHeaders || lower.startsWith("proxy-") || lower.startsWith("sec-")
}
