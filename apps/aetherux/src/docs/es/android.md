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
title: "Integración con Android"
layout: "default"
---

El SDK de Android de Aether (`com.google.aetherux.render`) renderiza diseños
binarios de IU precompilados y superficies de agentes en vivo de [A2UI](a2ui)
directamente mediante Jetpack Compose, sin `WebView` ni puentes de JavaScript en
las rutas declarativas. Puedes integrar `AetherHost` dentro de una tarjeta
individual, una hoja inferior o una ruta de una aplicación de Android existente,
o compilar y publicar una aplicación independiente de Android desde la CLI.

## Integra `AetherHost` en una aplicación de Android existente

Monta `AetherHost` dentro de cualquier pantalla existente de Jetpack
Compose, hoja inferior modal o elemento de `LazyColumn` para renderizar una ruta
inalámbrica controlada por el servidor o una tarjeta de agente A2UI que no sea
de confianza junto con tu IU actual en Compose:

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
import com.google.aetherux.render.HostFunctionRegistry
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.RouteResolver
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState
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

  // Sync host state into the embedded Aether surface
  LaunchedEffect(cartTotalCents) {
    stateStore.setState("cart.total_cents", cartTotalCents.toString())
  }

  // Register a host callback and resolve the initial bundled or cached route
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

Puntos clave de integración al incrustar superficies en una aplicación de
Android existente:

*   **Estado bidireccional (`StateStore`)**: envía estado del host hacia la
    superficie con `stateStore.setState(key, value)` y observa los cambios de la
    superficie de forma reactiva en Compose con `stateStore.observeState(key)`.
*   **Devoluciones de llamada del host (`HostFunctionRegistry`)**: expón
    funciones de devolución de llamada en Kotlin (como abrir hojas nativas de
    pago, analíticas o navegación) a las acciones `Aether.host("...")`. Las
    rutas que no son de confianza no pueden invocar una función del host a menos
    que pases explícitamente `allowUntrusted = true`. Consulta
    [Funciones del host](host_functions).
*   **Vistas nativas personalizadas**: envuelve widgets existentes de Jetpack
    Compose (como mapas, reproductores multimedia o animaciones Lottie) como
    paquetes gobernados por versión para que los diseños controlados por el
    servidor puedan componerlos con renderizado de respaldo automático en APK
    anteriores. Consulta [Vistas nativas](native_views).
*   **Liberación determinista**: tanto `AetherHostState` como `StateStore`
    implementan `AutoCloseable` y liberan de inmediato sus descriptores nativos
    de arena de Rust dentro de `onDispose` o `Activity.onDestroy()`.

## Compila y publica una aplicación de Android greenfield

Si estás creando una aplicación multiplataforma greenfield para Android, iOS,
Web y Flutter —o configurando un arnés de host dedicado para previsualizar
superficies integradas—, puedes generar y compilar el cliente de Android
(`client/android/harness`) directamente desde la CLI sin editar manualmente
archivos de Gradle ni `AndroidManifest.xml`:

```bash
# 1. Compile layouts and build the Android debug APK
make build-android

# 2. Launch on a connected device or emulator with live hot reload
make run-android

# 3. Synchronize changes from a remote development host to a local device
make sync
```

Durante la compilación, la cadena de herramientas ejecuta seis pasos
automáticamente:

1.  Compila las pantallas de Compose, SwiftUI, JSX y Flutter en diseños binarios
    de IU precompilados.
2.  Prepara los paquetes precompilados, los tokens de diseño y los estilos en
    `assets/` del APK.
3. Escribe los ajustes de red del servidor de `aether_app_config.json` en `assets/aether_network_config.json` (asignando `127.0.0.1` a `10.0.2.2` para el emulador de Android).
4. Genera íconos de lanzador en múltiples densidades a partir de `src/icon.svg` (`mipmap-{m,h,xh,xxh,xxxh}dpi` y XML de ícono adaptable).
5. Resuelve los paquetes de vistas nativas de la aplicación, los valida frente a `client_versions.json` y genera `NativeViewsRegistry.kt` a partir de los manifiestos de los paquetes.
6.  Invoca Gradle para ensamblar `app-debug.apk`.

### Monta `AetherHost` en una `MainActivity` independiente

En una aplicación independiente, `MainActivity.kt` monta `AetherHost` como
la vista raíz de Compose y cierra las arenas nativas cuando finaliza la
actividad:

<!-- snippet: host
object NativeViewsRegistry { fun registerAll() {} }
fun loadBundledAssets() {}
-->

```kotlin
package com.google.aetherux.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import com.google.aetherux.app.native.NativeViewsRegistry
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.AetherHost
import com.google.aetherux.render.AetherHostState

class MainActivity : ComponentActivity() {
  private val stateStore = StateStore()
  private val viewportState = AetherHostState()
  private val layoutCache = LayoutCache()

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    layoutCache.initialize(applicationContext)

    // Register version-approved native views
    NativeViewsRegistry.registerAll()

    // Load pre-bundled offline assets for immediate cold start
    loadBundledAssets()

    setContent {
      AetherHost(
        viewportState = viewportState,
        stateStore = stateStore,
        layoutCache = layoutCache,
        modifier = Modifier.fillMaxSize(),
      )
    }
  }

  override fun onDestroy() {
    viewportState.close()
    stateStore.close()
    layoutCache.close()
    super.onDestroy()
  }
}
```

### Ciclo de vida de arranque

En el siguiente diagrama se ilustra cómo se inicializa el cliente de Android al
abrirse:

```text
┌────────────────────────────────────────────────────────┐
│ 1. Launch app                                          │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 2. Load local bundled assets                           │
│    Render initial frame locally                        │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 3. Connect dev SSE stream (/_aether/api/v1/subscribe)  │
│    Live recomposition on code edits (hot reload)       │
└────────────────────────────────────────────────────────┘
```

1.  **Arranque en frío sin conexión**: al iniciarse, `MainActivity` lee los
    diseños empaquetados directamente desde los recursos del APK y renderiza el
    primer fotograma localmente sin esperar un viaje de ida y vuelta por la red.
2.  **Flujo de actualizaciones en vivo (SSE)**: en el modo de desarrollo, la
    aplicación se conecta a `/_aether/api/v1/subscribe?platform=android` para
    recibir actualizaciones de subárboles de IU y deltas de estado en tiempo
    real a medida que editas los archivos.

### Configura la red y la identidad visual

La canalización de compilación de Android lee los ajustes de red e identidad visual de tu proyecto directamente desde `aether_app_config.json`:

*   **Configuración de red**: configura el host y el puerto en el bloque
    `server` de `aether_app_config.json`. El script de compilación traduce
    automáticamente los endpoints `localhost` a la dirección de bucle invertido
    del emulador de Android (`10.0.2.2`):

    ```json
    {
    "host": "10.0.2.2",
    "port": 8080,
    "subscribe_path": "/_aether/api/v1/subscribe",
    "default_route": "/index",
    "client_version": "v1"
    }
    ```

* **Identidad visual de la aplicación**: el script de compilación completa la etiqueta de la aplicación en `res/values/strings.xml` (`@string/app_name`) a partir de la propiedad `"name"` en `aether_app_config.json`.

## Ejecuta durante el desarrollo

### Inicia el servidor de desarrollo

Para habilitar la recarga en caliente mediante SSE en vivo mientras desarrollas, inicia el servidor de desarrollo de Aether:

```bash
bin/aether dev --app=my-app
```

### Ejecuta desde Android Studio

1. Abre Android Studio, selecciona **Open** y navega hasta `apps/my-app/android` (o la raíz del proyecto).
2. Selecciona un dispositivo virtual de Android (AVD) con API 26 o posterior en el menú de dispositivos de la barra de herramientas.
3. Haz clic en **Run** (`Shift+F10`).

### Ejecuta desde la línea de comandos

También puedes instalar e iniciar el APK de depuración desde tu terminal
mediante Gradle y `adb`:

```bash
# Build and install the debug APK onto a running emulator or USB device
./gradlew :app:installDebug

# Launch the main activity
adb shell am start -n dev.aetherux.app/com.google.aetherux.app.MainActivity
```

## Publica una versión en producción

### Define el ID de aplicación y la versión

En `apps/my-app/android/app/build.gradle.kts`, define el ID de tu aplicación y los números de versión:

<!-- snippet: skip -->

```kotlin
android {
  namespace = "com.yourcompany.myapp"

  defaultConfig {
    applicationId = "com.yourcompany.myapp"
    minSdk = 26
    targetSdk = 35
    versionCode = 1
    versionName = "1.0.0"
  }
}
```

### Genera un almacén de claves de lanzamiento

Crea una clave de firma usando `keytool` de Java:

```bash
keytool -genkey -v -keystore release.keystore -alias my-release-key -keyalg RSA -keysize 2048 -validity 10000
```

### Configura la firma en Gradle

Actualiza `apps/my-app/android/app/build.gradle.kts` para hacer referencia a tu
almacén de claves de lanzamiento:

<!-- snippet: skip -->

```kotlin
android {
  signingConfigs {
    create("release") {
      storeFile = file("path/to/release.keystore")
      storePassword = System.getenv("KEYSTORE_PASSWORD")
      keyAlias = "my-release-key"
      keyPassword = System.getenv("KEY_PASSWORD")
    }
  }

  buildTypes {
    getByName("release") {
      isMinifyEnabled = true
      signingConfig = signingConfigs.getByName("release")
      proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
    }
  }
}
```

### Compila el paquete de lanzamiento

Compila el paquete de diseños de Aether para producción y ensambla el Android App Bundle (AAB) firmado:

```bash
# 1. Compile production Aether layouts and tokens
bin/aether build --mode=production --app=my-app

# 2. Assemble the signed release AAB
./gradlew :app:bundleRelease
```

En el caso de un host para desarrolladores (`"app_kind": "dev_host"`) destinado
a Google Play, agrega `--distribution store` en el primer paso para que el
paquete utilice `sandbox.external_routes.store.allow` en lugar de `allow`.
Gradle escribe el paquete resultante en
`apps/my-app/android/app/build/outputs/bundle/release/app-release.aab`.

### Sube el paquete a Google Play

1. Abre [Google Play Console](https://play.google.com/console) y crea o selecciona tu aplicación.
2. Completa los detalles de la ficha de Play Store (título, descripción, capturas de pantalla, ícono y URL de la política de privacidad).
3.  En **Release** > **Production** (o **Internal testing**), crea una versión y
    sube `app-release.aab`.
4.  Revisa el resumen de la versión y publica tu aplicación.

## Inspecciona errores y registros en tiempo de ejecución

Durante el desarrollo, el SDK de Android captura las excepciones no controladas y los errores de renderizado de Compose y los reenvía al servidor de desarrollo:

* **Informes de fallos**: captura excepciones no controladas, errores al adjuntar diseños y fallos de red en emuladores conectados o dispositivos físicos.
*   **Registros unificados**: los errores de Android capturados aparecen en la
    pestaña **Console** de Studio y se pueden consultar desde tu terminal con
    `bin/aether logs --source android` sin ejecutar `adb logcat`.
