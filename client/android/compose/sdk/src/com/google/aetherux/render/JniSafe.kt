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

import android.annotation.SuppressLint
import android.os.Build
import android.os.Trace
import androidx.annotation.Keep
import androidx.annotation.VisibleForTesting
import java.lang.ref.Reference

/**
 * Android compatibility utility for high-performance JNI operations. Provides safe fallback
 * implementations for Java 9+ features on older Android runtimes.
 */
@Keep
object JniSafe {
  @Volatile private var nativeLoaded = false

  // Systrace section names for the library load (cold-start reports key on them).
  private const val LOAD_LIBRARY_TRACE_SECTION = "Aether::LoadLibrary:System.loadLibrary"
  private const val LOAD_FULL_LIBRARY_TRACE_SECTION =
    "Aether::LoadLibrary:System.loadLibrary:aether_client_core_shared"
  private const val LOAD_LEAN_LIBRARY_TRACE_SECTION =
    "Aether::LoadLibrary:System.loadLibrary:aether_client_core_shared_lean"

  private const val FULL_LIBRARY = "aether_client_core_shared"
  private const val LEAN_LIBRARY = "aether_client_core_shared_lean"

  /**
   * Loads the Aether Rust shared library (`libaether_client_core_shared.so`, or the Boa-free
   * `libaether_client_core_shared_lean.so` when linked against the lean target) at most once per
   * process.
   *
   * Only the packaged library is attempted on the success path: see [librariesToLoad]. The other is
   * still tried if that load fails, and the first failure is the one rethrown.
   *
   * Traced as `Aether::LoadLibrary:System.loadLibrary` (every attempt, including `dlopen` and
   * `JNI_OnLoad`), with one nested section per attempted library.
   */
  @JvmStatic
  fun ensureNativeLoaded() {
    if (nativeLoaded) return
    synchronized(this) {
      if (nativeLoaded) return
      Trace.beginSection(LOAD_LIBRARY_TRACE_SECTION)
      try {
        var firstError: UnsatisfiedLinkError? = null
        for (library in librariesToLoad(JniSafe::class.java.classLoader)) {
          try {
            loadLibraryTraced(library)
            firstError = null
            break
          } catch (e: UnsatisfiedLinkError) {
            if (firstError == null) firstError = e
          }
        }
        firstError?.let { throw it }
      } finally {
        Trace.endSection()
      }
      nativeLoaded = true
    }
  }

  /**
   * The libraries [ensureNativeLoaded] attempts, in order.
   *
   * An app ships one of the two libraries, and trying the absent one first costs a thrown
   * [UnsatisfiedLinkError] (about a millisecond on a low-end device) on every cold start. On
   * Android the app's [dalvik.system.BaseDexClassLoader] answers which one is packaged: its
   * `findLibrary` is the lookup `System.loadLibrary` itself performs, so it covers both libraries
   * extracted to `nativeLibraryDir` and libraries stored uncompressed in the APK. The lean library
   * goes first only when it is packaged and the full one is not, so an app shipping the full
   * library (or both) loads exactly as before.
   *
   * Any other class loader (Robolectric and plain JVM tests, which load from `java.library.path`),
   * or a lookup that finds neither, keeps the full-then-lean order.
   */
  @VisibleForTesting
  @JvmStatic
  fun librariesToLoad(classLoader: ClassLoader?): List<String> {
    val dexLoader = classLoader as? dalvik.system.BaseDexClassLoader ?: return DEFAULT_LOAD_ORDER
    return librariesToLoad { name ->
      try {
        dexLoader.findLibrary(name)
      } catch (_: RuntimeException) {
        null
      }
    }
  }

  /** [librariesToLoad] over a `findLibrary` lookup returning a path or null. */
  @VisibleForTesting
  @JvmStatic
  fun librariesToLoad(findLibrary: (String) -> String?): List<String> =
    if (findLibrary(FULL_LIBRARY) == null && findLibrary(LEAN_LIBRARY) != null) {
      LEAN_FIRST
    } else {
      DEFAULT_LOAD_ORDER
    }

  private val DEFAULT_LOAD_ORDER = listOf(FULL_LIBRARY, LEAN_LIBRARY)
  private val LEAN_FIRST = listOf(LEAN_LIBRARY, FULL_LIBRARY)

  private fun loadLibraryTraced(library: String) {
    Trace.beginSection(
      if (library == LEAN_LIBRARY) LOAD_LEAN_LIBRARY_TRACE_SECTION
      else LOAD_FULL_LIBRARY_TRACE_SECTION
    )
    try {
      System.loadLibrary(library)
    } finally {
      Trace.endSection()
    }
  }

  /**
   * Lazily registers the JNI native method table for [clazz] on its first `<clinit>` so
   * `JNI_OnLoad` does not need to force-load optional classes during cold start.
   */
  @JvmStatic
  fun ensureClassRegistered(className: String, clazz: Class<*>) {
    ensureNativeLoaded()
    nativeRegisterClass(className, clazz)
  }

  @JvmStatic @Keep private external fun nativeRegisterClass(className: String, clazz: Class<*>)

  /**
   * Prevents the garbage collector from reclaiming [ref] while a native call is in progress. Safe
   * for all Android API levels (uses [Reference.reachabilityFence] on API >= 28, and a
   * compiler-opaque fallback on older runtimes).
   */
  @SuppressLint("NewApi")
  @JvmStatic
  fun reachabilityFence(ref: Any) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
      Reference.reachabilityFence(ref)
    } else {
      // Safe JVM fallback: write to a volatile variable or execute a synchronized block
      // to prevent the JIT compiler from optimizing away the reference before this point.
      synchronized(ref) {
        // No-op, just forces reachability
      }
    }
  }
}
