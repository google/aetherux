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

import com.google.common.truth.Truth.assertThat
import java.lang.reflect.InvocationTargetException
import java.lang.reflect.Method
import java.lang.reflect.Modifier
import org.junit.BeforeClass
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

/**
 * Verifies that `JNI_OnLoad` binds every generated node accessor, now split over the
 * `UpbNodeBridge0`, `UpbNodeBridge1`, ... objects, exactly once.
 *
 * A native declared on a bridge object but missing from the Rust table throws
 * [UnsatisfiedLinkError] when called; one listed in the table for the wrong object fails
 * registration, so the library does not load at all. Calling every native once therefore covers
 * both directions.
 *
 * Also covers how [JniSafe] picks which library to load.
 */
@RunWith(RobolectricTestRunner::class)
class UpbNodeBridgeRegistrationTest {

  companion object {
    /** `_JNI_CLASS_MAX_NATIVES` in `tools/gen_node_accessors.py`. */
    private const val MAX_NATIVES_PER_CLASS = 64

    @BeforeClass
    @JvmStatic
    fun setupNativeLibraries() {
      System.loadLibrary("aether_client_core_shared")
    }

    private fun bridgeClasses(): List<Class<*>> {
      val classes = mutableListOf<Class<*>>()
      while (true) {
        classes +=
          try {
            Class.forName("com.google.aetherux.render.UpbNodeBridge${classes.size}")
          } catch (_: ClassNotFoundException) {
            return classes
          }
      }
    }

    private fun nativesOf(cls: Class<*>): List<Method> =
      cls.declaredMethods.filter { Modifier.isNative(it.modifiers) }.sortedBy { it.name }

    /** Arguments that resolve no tree: viewport 0 makes every read return its default. */
    private fun defaultArgs(method: Method): Array<Any?> =
      method.parameterTypes
        .map { type ->
          when (type) {
            java.lang.Long.TYPE -> 0L
            Integer.TYPE -> 0
            String::class.java -> ""
            else -> throw AssertionError("unexpected parameter type $type on ${method.name}")
          }
        }
        .toTypedArray()
  }

  @Test
  fun accessorsAreSplitOverSmallClasses() {
    val classes = bridgeClasses()
    assertThat(classes.size).isGreaterThan(1)
    for (cls in classes) {
      val count = nativesOf(cls).size
      assertThat(count).isGreaterThan(0)
      assertThat(count).isAtMost(MAX_NATIVES_PER_CLASS)
    }
  }

  @Test
  fun everyAccessorIsDeclaredOnce() {
    val names = bridgeClasses().flatMap { cls -> nativesOf(cls).map { it.name } }
    assertThat(names).containsNoDuplicates()
  }

  @Test
  fun everyAccessorOnEveryClassIsBound() {
    var called = 0
    for (cls in bridgeClasses()) {
      for (method in nativesOf(cls)) {
        try {
          method.invoke(null, *defaultArgs(method))
        } catch (e: InvocationTargetException) {
          throw AssertionError("${cls.simpleName}.${method.name} is not bound", e.targetException)
        }
        called++
      }
    }
    assertThat(called).isGreaterThan(MAX_NATIVES_PER_CLASS)
  }

  @Test
  fun libraryLoadOrderFollowsThePackagedLibrary() {
    val full = "aether_client_core_shared"
    val lean = "aether_client_core_shared_lean"
    fun order(vararg packaged: String) = JniSafe.librariesToLoad { name ->
      if (name in packaged) "/lib/lib$name.so" else null
    }

    assertThat(order(lean)).containsExactly(lean, full).inOrder()
    assertThat(order(full)).containsExactly(full, lean).inOrder()
    assertThat(order(full, lean)).containsExactly(full, lean).inOrder()
    assertThat(order()).containsExactly(full, lean).inOrder()
    // Robolectric's class loader is not a BaseDexClassLoader: keep the default order.
    assertThat(JniSafe.librariesToLoad(javaClass.classLoader)).containsExactly(full, lean).inOrder()
  }
}
