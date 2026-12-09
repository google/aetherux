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
title: "Compilar paquetes de lanzamiento nativos"
sidebar_title: "Compilar paquetes de lanzamiento nativos"
description: "Compila, firma y publica Android App Bundles independientes, archivos para App Store de iOS, distribuciones web y paquetes de Flutter desde un proyecto de Aether."
layout: "default"
---

Una vez que generes la estructura de tu app y la previsualices (consulta
[Crear y previsualizar una app](multiplatform_apps)), `aether build`
compila las rutas en cargas útiles de Protocol Buffers, prepara los
recursos `bundle.bin` sin conexión y los tokens de diseño, valida
`client_versions.json` y genera enlaces de `NativeViewsRegistry` para
cada plataforma de destino.

## Compilaciones de lanzamiento por plataforma

=== "Android"

Compila y firma el arnés independiente de Jetpack Compose
(`MainActivity` monta un `AetherHost` de pantalla completa sobre
recursos sin conexión preempaquetados y cierra las arenas en
`onDestroy()`):

1.  Ensambla e inicia una compilación de depuración en un dispositivo
    conectado o en un emulador con API 26+:

    ```bash
    aether build --platform=android
    cd android && ./gradlew :app:installDebug
    adb shell am start -n dev.aetherux.app/com.google.aetherux.app.MainActivity
    ```

    También puedes abrir `android/` en Android Studio y hacer clic en
    **Run** (o ejecutar `make build-android` y `make run-android` en una
    copia del repositorio de código fuente).

2.  Configura `namespace`, `applicationId`, `versionCode` y
    `versionName` en `android/app/build.gradle.kts` y luego genera un
    almacén de claves de lanzamiento:

    ```bash
    keytool -genkey -v -keystore release.keystore -alias my-release-key \
      -keyalg RSA -keysize 2048 -validity 10000
    ```

3.  Apunta `signingConfigs.create("release")` en
    `android/app/build.gradle.kts` a `release.keystore` con
    `isMinifyEnabled = true`, compila los diseños de producción y
    ensambla el Android App Bundle firmado (`.aab`):

    ```bash
    aether build --mode=production --platform=android
    cd android && ./gradlew :app:bundleRelease
    ```

    Para un host de desarrollador (`"app_kind": "dev_host"`) destinado a
    Google Play, pasa `--distribution store` para que el paquete incluya
    `sandbox.external_routes.store.allow`.

4.  Sube `android/app/build/outputs/bundle/release/app-release.aab` en
    [Google Play Console](https://play.google.com/console) en
    **Release** > **Production**.

=== "iOS"

Compila y archiva el arnés independiente de SwiftUI (`ContentView`
inicializa `LayoutCache` en SQLite, carga los diseños sin conexión de
`Bundle.main` y monta `AetherHost`):

1.  Compila los diseños y ejecútalos en el simulador de iOS:

    ```bash
    aether build --platform=ios
    xcrun simctl boot "iPhone 16 Pro"
    xcodebuild -scheme AetherApp \
      -destination "platform=iOS Simulator,name=iPhone 16 Pro"
    ```

    También puedes ejecutar `open ios` y presionar `Cmd+R` en Xcode (o
    `make build-ios` y `make run-ios` en una copia del repositorio de
    código fuente).

2.  Registra un App ID en [Apple Developer](https://developer.apple.com)
    en **Certificates, Identifiers and Profiles** y define
    `CFBundleIdentifier` en `ios/Info.plist`.

3.  Abre `ios/` en Xcode, selecciona el destino **AetherApp**, abre
    **Signing and Capabilities**, habilita **Automatically manage
    signing** y elige tu equipo.

4.  Compila el paquete de diseños de producción:

    ```bash
    aether build --mode=production --platform=ios
    ```

    Para un host de desarrollador (`"app_kind": "dev_host"`) destinado a
    TestFlight o App Store, pasa `--distribution store`.

5.  En Xcode, selecciona **Any iOS Device (arm64)**, elige **Product** >
    **Archive**, haz clic en **Distribute App** > **App Store Connect**
    > **Upload** y envíalo en
    [App Store Connect](https://appstoreconnect.apple.com).

=== "Web"

Compila una distribución web independiente estática o renderizada en el
servidor:

1.  Compila el paquete web de producción:

    ```bash
    aether build --mode=production --platform=web
    ```

    El empaquetador escribe HTML prerrenderizado, hojas de estilo con
    hash de contenido y el entorno de ejecución Direct-DOM minificado
    (menos de `8 kB` comprimido con gzip para páginas declarativas,
    menos de `40 kB` para SPA completas) en `dist/_aether/` y monta la
    pantalla raíz en `<div id="aether-root">`.

2.  Sube `dist/` a un bucket estático o CDN, o sírvelo dinámicamente:
    consulta [Desplegar en CDN y hosts estáticos](production) y
    [Configurar el servidor](server).

=== "Flutter"

Compila y empaqueta el arnés independiente opcional de Flutter
(`AppScreen` carga paquetes sin conexión desde `assets/aether/` mediante
`AppBundle.load()` y se suscribe a actualizaciones por SSE):

1.  Verifica tu SDK de Flutter (`3.32+`) y prepara el proyecto:

    ```bash
    aether doctor --platform=flutter
    aether build --platform=flutter
    cd flutter && flutter run
    ```

2.  Compila los diseños de producción y genera los artefactos de
    lanzamiento:

    ```bash
    aether build --mode=production --platform=flutter
    cd flutter && flutter build appbundle   # or flutter build ipa / web
    ```

## Tamaño reducido del binario y verificaciones de tienda

*   **Eliminar el motor de JS (`"scripting": "disabled"`)**: Las
    pantallas declarativas se compilan en AST de CEL y comandos tipados;
    deshabilitar el scripting vincula el núcleo nativo ligero (`~380 KB`
    frente a `~1.9 MB` comprimido). Consulta
    [Diferencias entre dialectos y modo ligero](compatibility).
*   **Política de distribución en tiendas (`--distribution store`)**:
    Aplica `sandbox.external_routes.store.allow`, rechaza comodines `"*"`
    y bloquea paquetes precompilados obsoletos (`AE6001` a `AE6005`).
*   **Verificación previa de herramientas**: Ejecuta `aether doctor` en
    CI antes del empaquetado nativo para verificar las versiones de JDK
    17, Android SDK, Xcode o Flutter.

## Siguientes pasos

*   [Desplegar en CDN y hosts estáticos](production): Publica
    actualizaciones inalámbricas (OTA) `.pb` y paquetes web estáticos
    sin enviar un nuevo binario a las tiendas.
*   [Configurar el servidor](server): Habilita canales SSE en vivo,
    acciones del servidor o FFI C-ABI en el mismo proceso.
*   [Notificaciones push](notifications): Conecta credenciales de FCM,
    APNs y Web Push para compilaciones de producción.
