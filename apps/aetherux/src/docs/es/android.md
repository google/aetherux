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

Aether proporciona una canalización de cliente Android basada en configuración y construida sobre Jetpack Compose, con empaquetado de recursos sin conexión y recarga en caliente (hot reload) en vivo mediante Server-Sent Events (SSE).

## Generación de estructura y compilación

Puedes compilar y ejecutar el arnés del cliente Android (`client/android/harness`) o generar la estructura de nuevos proyectos de Android con la CLI sin editar manualmente archivos de Gradle ni `AndroidManifest.xml`:

```bash
# 1. Compile layouts and build the Android debug APK
make build-android

# 2. Launch on a connected device or emulator with live hot reload
make run-android

# 3. Synchronize changes from a remote development host to a local device
make sync
```

Durante la compilación, la cadena de herramientas realiza automáticamente los siguientes pasos:

1.  Compila las pantallas en Compose, SwiftUI, JSX y Flutter en diseños binarios
    de interfaz precompilados.
2. Prepara los paquetes precompilados, los tokens de diseño y los estilos en el directorio `assets/` del APK.
3. Escribe los ajustes de red del servidor de `aether_app_config.json` en `assets/aether_network_config.json` (asignando `127.0.0.1` a `10.0.2.2` para el emulador de Android).
4. Genera íconos de lanzador en múltiples densidades a partir de `src/icon.svg` (`mipmap-{m,h,xh,xxh,xxxh}dpi` y XML de ícono adaptable).
5. Resuelve los paquetes de vistas nativas de la aplicación, los valida frente a `client_versions.json` y genera `NativeViewsRegistry.kt` a partir de los manifiestos de los paquetes.
6. Invoca a Gradle para ensamblar `app-debug.apk`.

## Lienzo del área visible (Viewport canvas)

La actividad host (`MainActivity.kt`) monta `UiViewportCanvas` para renderizar los diseños compilados con Jetpack Compose y libera los recursos al destruirse la actividad:

```kotlin
package com.google.aetherux.app

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.ui.Modifier
import com.google.aetherux.render.UiViewportCanvas
import com.google.aetherux.render.UiViewportState
import com.google.aetherux.render.StateStore
import com.google.aetherux.render.LayoutCache
import com.google.aetherux.app.native.NativeViewsRegistry

class MainActivity : ComponentActivity() {
  private val stateStore = StateStore()
  private val viewportState = UiViewportState()
  private val layoutCache = LayoutCache()

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    layoutCache.initialize(applicationContext)

    // Register version-approved native views
    NativeViewsRegistry.registerAll()

    // Load pre-bundled offline assets for immediate cold start
    loadBundledAssets()

    setContent {
      UiViewportCanvas(
        viewportState = viewportState,
        stateStore = stateStore,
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

## Ciclo de vida de arranque

En el siguiente diagrama se ilustra cómo se inicializa el cliente de Android al iniciarse:

```text
┌────────────────────────────────────────────────────────┐
│ 1. Launch app                                          │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 2. Load local bundled assets (AetherBundle.load())     │
│    Render initial frame locally                        │
└──────────────────────────┬─────────────────────────────┘
                           ▼
┌────────────────────────────────────────────────────────┐
│ 3. Connect dev SSE stream (/_aether/api/v1/subscribe)  │
│    Live recomposition on code edits (hot reload)       │
└────────────────────────────────────────────────────────┘
```

1. **Arranque en frío sin conexión**: al iniciarse, `MainActivity` lee los diseños empaquetados directamente desde los recursos (`assets`) del APK y renderiza el primer fotograma localmente sin esperar un viaje de ida y vuelta por la red.
2. **Flujo de actualizaciones en vivo (SSE)**: en el modo de desarrollo, la aplicación se conecta a `/_aether/api/v1/subscribe?platform=android` para recibir actualizaciones de subárboles de la IU y deltas de estado en tiempo real a medida que editas los archivos.

## Redes e identidad visual

La canalización de compilación de Android lee los ajustes de red e identidad visual de tu proyecto directamente desde `aether_app_config.json`:

* **Configuración de red**: configuras el host y el puerto en el bloque `server` de `aether_app_config.json`. El script de compilación traduce automáticamente los endpoints localhost para el emulador de Android:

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

## Flujo de trabajo de desarrollo

### Iniciar el servidor de desarrollo

Para habilitar la recarga en caliente mediante SSE en vivo mientras desarrollas, inicia el servidor de desarrollo de Aether:

```bash
bin/aether dev --app=my-app
```

> [!NOTE]
> El emulador de Android se comunica con el `localhost` de tu máquina host a través de la dirección de bucle invertido (loopback) `10.0.2.2`, que la cadena de herramientas de compilación escribe automáticamente en `assets/aether_network_config.json`.

### Ejecutar desde Android Studio

1. Abre Android Studio, selecciona **Open** y navega hasta `apps/my-app/android` (o la raíz del proyecto).
2. Selecciona un dispositivo virtual de Android (AVD) con API 26 o posterior en el menú de dispositivos de la barra de herramientas.
3. Haz clic en **Run** (`Shift+F10`).

### Ejecutar desde la línea de comandos

También puedes instalar e iniciar el APK de depuración desde tu terminal usando Gradle y `adb`:

```bash
# Build and install the debug APK onto a running emulator or USB device
./gradlew :app:installDebug

# Launch the main activity
adb shell am start -n dev.aetherux.app/com.google.aetherux.app.MainActivity
```

## Lanzamiento en producción

### Configurar el ID de aplicación y la versión

En `apps/my-app/android/app/build.gradle.kts`, define el ID de tu aplicación y los números de versión:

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

### Generar un almacén de claves de lanzamiento

Crea una clave de firma usando la herramienta `keytool` de Java:

```bash
keytool -genkey -v -keystore release.keystore -alias my-release-key -keyalg RSA -keysize 2048 -validity 10000
```

### Configurar la firma en Gradle

Actualiza `apps/my-app/android/app/build.gradle.kts` para hacer referencia a tu almacén de claves (keystore) de lanzamiento:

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

### Compilar el paquete de lanzamiento

Compila el paquete de diseños de Aether para producción y ensambla el Android App Bundle (AAB) firmado:

```bash
# 1. Compile production Aether layouts and tokens
bin/aether build --mode=production --app=my-app

# 2. Assemble the signed release AAB
./gradlew :app:bundleRelease
```

Gradle escribe el paquete de salida en `apps/my-app/android/app/build/outputs/bundle/release/app-release.aab`.

### Subir a Google Play

1. Abre [Google Play Console](https://play.google.com/console) y crea o selecciona tu aplicación.
2. Completa los detalles de la ficha de Play Store (título, descripción, capturas de pantalla, ícono y URL de la política de privacidad).
3. En **Producción** (o **Pruebas internas** dentro de la sección de lanzamientos), crea una versión nueva y sube `app-release.aab`.
4. Revisa el resumen de la versión y lanza tu aplicación.

## Informes de errores en tiempo de ejecución y registros

Durante el desarrollo, el SDK de Android captura las excepciones no controladas y los errores de renderizado de Compose y los reenvía al servidor de desarrollo:

* **Informes de fallos**: captura excepciones no controladas, errores al adjuntar diseños y fallos de red en emuladores conectados o dispositivos físicos.
* **Registros unificados**: los errores de Android capturados aparecen en la pestaña **Console** de Studio y se pueden inspeccionar desde la terminal con `bin/aether logs --source android` sin necesidad de ejecutar `adb logcat`.
