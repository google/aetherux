---
# Copyright 2026 Google LLC
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.
title: "Integrar en Android"
sidebar_title: "Android"
description: "Instala el SDK de Jetpack Compose para Android de Aether e integra superficies nativas A2UI o dirigidas por servidor con AetherHost."
layout: "default"
---

Instala `com.google.aetherux:aether-compose` para integrar superficies A2UI
en vivo y dirigidas por servidor dentro de cualquier pantalla de Jetpack
Compose, hoja inferior modal o elemento de `LazyColumn`. Las superficies se
renderizan directamente mediante Compose sin `WebView` ni puente de
JavaScript en las rutas declarativas.

## Antes de comenzar

*   **SDK de Android**: API 26 (Android 8.0) o superior.
*   **Jetpack Compose**: 1.5 o superior.
*   **Kotlin**: 2.1 o superior, con el plugin de Gradle del compilador de
    Compose.
*   **Cadena de herramientas de Java**: JDK 17 con desugaring de bibliotecas
    principales habilitado.

## Instala el SDK

1.  Agrega JitPack a `dependencyResolutionManagement` en
    `settings.gradle.kts`:

    <!-- snippet: skip -->

    ```kotlin
    dependencyResolutionManagement {
      repositories {
        google()
        mavenCentral()
        maven("https://jitpack.io")
      }
    }
    ```

2.  Habilita el desugaring de bibliotecas principales y agrega el SDK de
    Aether Compose en el archivo `build.gradle.kts` de tu módulo:

    <!-- snippet: skip -->

    ```kotlin
    android {
      defaultConfig {
        minSdk = 26
      }
      compileOptions {
        isCoreLibraryDesugaringEnabled = true
      }
    }

    dependencies {
      coreLibraryDesugaring("com.android.tools:desugar_jdk_libs:2.1.5")
      implementation("com.google.aetherux:aether-compose:1.2.0")
    }
    ```

    Si prefieres compilar e instalar el SDK localmente desde una copia del
    repositorio, ejecuta `./gradlew :client_android_sdk:publishToMavenLocal`
    y agrega `mavenLocal()` a tu bloque de repositorios.

El SDK declarativo de Android agrega `2.6 MB` comprimidos a una app de
Compose existente, o `4.2 MB` cuando se incluye el motor de JavaScript
integrado para rutas con scripts. Consulta
[Por qué Aether](why#runtime-cost) para ver el desglose completo.

## Integra `AetherHost`

Monta `AetherHost` dentro de cualquier función `@Composable` existente,
sincroniza el estado del host mediante `StateStore`, registra callbacks con
`HostFunctionRegistry` y libera los descriptores nativos de la arena en
`onDispose`:

<!-- snippet: host -->

```kotlin
package com.example.shop.checkout

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.applyResolvedRoute

@Composable
fun CheckoutPromoSection(
  cartTotalCents: Int,
  onApplyCoupon: (String) -> Unit,
) {
  val context = LocalContext.current.applicationContext
  val stateStore = remember { StateStore() }
  val viewportState = remember { AetherHostState() }
  val layoutCache = remember { LayoutCache().apply { initialize(context) } }

  // Sync host state into the embedded Aether surface.
  LaunchedEffect(cartTotalCents) {
    stateStore.setState("cart.total_cents", cartTotalCents.toString())
  }

  // Register a host callback and resolve the initial bundled or cached route.
  DisposableEffect(Unit) {
    HostFunctionRegistry.register("shop.applyCoupon") { call ->
      call.args["code"]?.let(onApplyCoupon)
      null
    }
    RouteResolver.resolveLocal("/promo-banner", layoutCache)?.let { route ->
      applyResolvedRoute(route, viewportState, stateStore, layoutCache)
    }

    onDispose {
      HostFunctionRegistry.unregister("shop.applyCoupon")
      viewportState.close()
      stateStore.close()
      layoutCache.close()
    }
  }

  Column(modifier = Modifier.fillMaxWidth().padding(16.dp)) {
    Text("Recommended offer", style = MaterialTheme.typography.titleMedium)
    AetherHost(
      viewportState = viewportState,
      stateStore = stateStore,
      layoutCache = layoutCache,
      modifier = Modifier.fillMaxWidth(),
    )
  }
}
```

## Conecta el estado, las funciones del host y las vistas nativas

*   **Estado bidireccional (`StateStore`)**: Envía el estado de Kotlin a la
    superficie con `stateStore.setState(key, value)` y observa los cambios
    de la superficie en Compose con `stateStore.observeState(key)`.
*   **Callbacks del host (`HostFunctionRegistry`)**: Expón acciones de
    Kotlin (como hojas de pago nativas, analíticas o navegación) a
    `Aether.host("...")`. Las rutas no confiables no pueden invocar una
    función del host a menos que pases `allowUntrusted = true`. Consulta
    [Funciones del host](host_functions).
*   **Vistas nativas personalizadas**: Envuelve widgets de Compose
    existentes (mapas, reproductores multimedia o animaciones Lottie) como
    paquetes condicionados por versión con respaldo automático en APK
    anteriores. Consulta [Vistas nativas](native_views).
*   **Liberación determinista**: `AetherHostState`, `StateStore` y
    `LayoutCache` implementan `AutoCloseable` y liberan sus descriptores de
    arena en Rust de inmediato en `onDispose` o `Activity.onDestroy()`.

## Solución de problemas

*   **Registros unificados del entorno de ejecución**: Durante el
    desarrollo, el SDK reenvía las excepciones no controladas y los errores
    de adjunción de diseño a `aether dev`. Consúltalos con
    `aether logs --source android` sin ejecutar `adb logcat`.
*   **Reducción de lanzamiento con R8**: El AAR incluye
    `consumerProguardFiles` para conservar automáticamente los puntos de
    entrada JNI (`AetherJniBridge`, `UpbNodeAccessors` y
    `StateChangeListener`) cuando `isMinifyEnabled = true`.

## Próximos pasos

*   Transmite respuestas de agentes en vivo dentro de `AetherHost` en
    [Transmitir superficies A2UI en vivo](a2ui).
*   Compila y publica una app de Android independiente desde cero en
    [Crear y previsualizar una app](multiplatform_apps).
*   Revisa los detalles internos del entorno de ejecución de Android en
    [`client/android/compose/README.md`](https://github.com/google/aetherux/blob/main/client/android/compose/README.md).
