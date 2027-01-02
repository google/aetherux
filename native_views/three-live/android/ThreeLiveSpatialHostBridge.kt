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

package com.google.aetherux.views.threelive

import com.google.aetherux.render.StateStore
import com.google.threelive.ThreeLiveRenderer
import java.lang.reflect.Constructor
import java.lang.reflect.Method
import java.lang.reflect.Proxy
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicReference

/**
 * Optional, zero-dependency bridge registering a `<ThreeLive>` viewport's [ThreeLiveRenderer]
 * in `@aether/spatial-panel`'s `SpatialPanelHostRegistry` via reflection when both packages are
 * linked in the same app. Apps that install `@aether/three-live` alone incur zero cost and
 * never require `@aether/spatial-panel` on the classpath.
 */
object ThreeLiveSpatialHostBridge {
  private class RegistryApi(
    val registryInstance: Any,
    val registerIfAbsentMethod: Method,
    val unregisterMethod: Method,
    val hostInterface: Class<*>,
    val pointCtor: Constructor<*>,
  )

  private val api: RegistryApi? by lazy {
    runCatching {
      val registryCls =
        Class.forName("com.google.aetherux.views.spatialpanel.SpatialPanelHostRegistry")
      val hostCls = Class.forName("com.google.aetherux.views.spatialpanel.SpatialPanelHost")
      val pointCls = Class.forName("com.google.aetherux.views.spatialpanel.SpatialProjectedPoint")
      val instance = registryCls.getField("INSTANCE").get(null) ?: return@runCatching null
      val registerIfAbsent =
        registryCls.getMethod(
          "registerIfAbsent",
          StateStore::class.java,
          String::class.java,
          hostCls,
        )
      val unregister =
        registryCls.getMethod("unregister", StateStore::class.java, String::class.java, hostCls)
      val ctor =
        pointCls.getConstructor(
          Float::class.javaPrimitiveType,
          Float::class.javaPrimitiveType,
          Float::class.javaPrimitiveType,
          Boolean::class.javaPrimitiveType,
        )
      RegistryApi(instance, registerIfAbsent, unregister, hostCls, ctor)
    }.getOrNull()
  }

  /**
   * Registers [renderer] under `(store, targetId)` for `fallbackMode="projected"` screen-space
   * node projection without displacing any explicit host already registered at that key.
   * Returns an idempotent [AutoCloseable] to unregister on disposal, or `null` when
   * `@aether/spatial-panel` is not linked or an explicit host already owns the key.
   */
  fun register(store: StateStore, targetId: String, renderer: ThreeLiveRenderer): AutoCloseable? {
    val resolved = api ?: return null
    val closed = AtomicBoolean(false)
    val activeRenderer = AtomicReference<ThreeLiveRenderer?>(renderer)
    val proxy =
      Proxy.newProxyInstance(resolved.hostInterface.classLoader, arrayOf(resolved.hostInterface)) {
        self,
        method,
        args ->
        when (method.name) {
          "isSpatialSessionActive",
          "getSpatialSessionActive" -> false
          "projectNodeToScreen" -> {
            if (closed.get()) return@newProxyInstance null
            val current = activeRenderer.get() ?: return@newProxyInstance null
            val nodeName = args?.getOrNull(0) as? String ?: return@newProxyInstance null
            val ox = (args.getOrNull(1) as? Number)?.toFloat() ?: 0f
            val oy = (args.getOrNull(2) as? Number)?.toFloat() ?: 0f
            val oz = (args.getOrNull(3) as? Number)?.toFloat() ?: 0f
            val pt = current.projectNodeToScreen(nodeName, ox, oy, oz) ?: return@newProxyInstance null
            resolved.pointCtor.newInstance(pt.x, pt.y, pt.z, pt.visible)
          }
          "mountPanel",
          "updatePanel",
          "unmountPanel" -> Unit
          "equals" -> self === args?.getOrNull(0)
          "hashCode" -> System.identityHashCode(self)
          "toString" -> "ThreeLiveSpatialHost($targetId)"
          else -> null
        }
      }
    val registered =
      runCatching {
        resolved.registerIfAbsentMethod.invoke(resolved.registryInstance, store, targetId, proxy)
          as? Boolean ?: false
      }.getOrDefault(false)
    if (!registered) {
      closed.set(true)
      activeRenderer.set(null)
      return null
    }
    return AutoCloseable {
      if (closed.compareAndSet(false, true)) {
        activeRenderer.set(null)
        runCatching {
          resolved.unregisterMethod.invoke(resolved.registryInstance, store, targetId, proxy)
        }
      }
    }
  }
}
