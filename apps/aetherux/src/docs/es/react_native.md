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
title: "Integrar en React Native"
sidebar_title: "React Native"
description: "Instala @aetherux/react-native para renderizar superficies nativas de Aether con Jetpack Compose y SwiftUI dentro de una app de React Native."
layout: "default"
---

Instala `@aetherux/react-native` para integrar superficies nativas de Aether
y [A2UI](a2ui) dentro de una pantalla de React Native. Las superficies se
renderizan de forma nativa mediante el host de Jetpack Compose de Aether en
Android y el host de SwiftUI en iOS, sin `WebView` ni JavaScript en la ruta
de renderizado.

El paquete envuelve el `AetherHost` nativo descrito en
[Integrar en Android](android) e [Integrar en iOS](ios), y recibe una URL de
ruta en lugar de objetos de estado nativos.

## Antes de comenzar

*   **React Native**: 0.76 o superior con New Architecture habilitada.
*   **Android**: API 26 (Android 8.0) o superior.
*   **iOS**: iOS 16.0 o superior.

Expo Go no puede cargar código nativo personalizado. En una app de Expo,
usa una
[compilación de desarrollo](https://docs.expo.dev/develop/development-builds/introduction/).

## Instala el paquete

1.  Agrega el paquete a tu app:

    ```bash
    npm install @aetherux/react-native
    ```

2.  Aumenta `minSdkVersion` a 26 en `android/build.gradle`:

    <!-- snippet: skip -->

    ```groovy
    buildscript {
      ext {
        minSdkVersion = 26
      }
    }
    ```

3.  Habilita el desugaring de bibliotecas principales en
    `android/app/build.gradle`:

    <!-- snippet: skip -->

    ```groovy
    android {
      compileOptions {
        coreLibraryDesugaringEnabled true
      }
    }
    dependencies {
      coreLibraryDesugaring "com.android.tools:desugar_jdk_libs:2.1.5"
    }
    ```

4.  Agrega JitPack a `android/build.gradle` para que Gradle pueda resolver
    `com.google.aetherux:aether-compose` (puedes reemplazar la coordenada
    con la propiedad `aetherAndroidSdk` en `android/gradle.properties`):

    <!-- snippet: skip -->

    ```groovy
    allprojects {
      repositories {
        maven { url "https://jitpack.io" }
      }
    }
    ```

5.  Establece el destino de implementación de iOS en 16 dentro de
    `ios/Podfile` e instala los pods:

    ```bash
    cd ios && bundle exec pod install
    ```

`@aetherux/react-native` agrega `5.0 MB` comprimidos en Android (`6.6 MB`
con JS), ya que incorpora Compose Runtime y Material 3, y `3.3 MB` en iOS
(`4.8 MB` con JS). Consulta [Por qué Aether](why#runtime-cost) para obtener
más detalles.

## Integra `AetherHost`

Renderiza `AetherHost` con una URL de ruta absoluta y una altura explícita o
`flex: 1` (la superficie se desplaza internamente):

<!-- snippet: skip -->

```tsx
import {AetherHost} from '@aetherux/react-native';

export function PromoCard({cartCount}: {cartCount: number}) {
  return (
    <AetherHost
      source="https://example.com/promo"
      trust="trusted"
      state={{'cart.count': cartCount}}
      style={{height: 240}}
    />
  );
}
```

Pasa props para configurar la confianza, el estado compartido y los
callbacks del host:

| Prop | Tipo | Descripción |
| :--- | :--- | :--- |
| `source` | `string` | URL absoluta de la ruta. |
| `trust` | `'trusted'` o `'untrusted'` | Límite máximo de confianza de la ruta (`'untrusted'` de forma predeterminada). |
| `state` | `Record<string, JSON>` | Claves y valores de estado escritos en la superficie. |
| `watchKeys` | `string[]` | Claves cuyos cambios activan `onStateChange`. |
| `onStateChange` | `(key, value) => void` | Se llama cuando cambia una clave observada en la superficie. |
| `hostFunctions` | `string[]` | Nombres de funciones del host que la superficie puede llamar. |
| `onHostCall` | `(name, args) => void` | Se llama en cada invocación al host. |
| `onNavigate` | `(url, {replace}) => void` | Se llama cuando la superficie solicita navegación. |
| `onError` | `(message) => void` | Se llama cuando la ruta no se puede cargar. |
| `style` | `ViewStyle` | Estilo de diseño para la vista nativa. |

## Configura la confianza

Una ruta se ejecuta como confiable (acceso completo al estado de la app y a
las funciones del host) o no confiable (confinada a claves `sandbox.*` y a
su lista de RPC permitidas). La prop `trust` limita el nivel máximo de la
superficie:

*   **`untrusted`** *(predeterminado)*: Todas las rutas se ejecutan como no
    confiables. Usa este modo para superficies [A2UI](a2ui) generadas por
    agentes o contenido de terceros.
*   **`trusted`**: Se ejecuta como confiable cuando el servidor establece
    `X-Aether-Trust: 1` (o `is_trusted` en un diseño estático); las demás
    rutas siguen ejecutándose como no confiables.

## Comparte el estado

La prop `state` escribe las claves modificadas en el almacén de estado de la
superficie (los valores que no son cadenas se serializan como JSON). Quitar
una clave de `state` no la borra dentro de la superficie. Incluye claves en
`watchKeys` y controla `onStateChange` para observar las mutaciones
realizadas por la superficie:

<!-- snippet: skip -->

```tsx
const [count, setCount] = React.useState(0);

<AetherHost
  source="https://example.com/counter"
  trust="trusted"
  state={{count}}
  watchKeys={['count']}
  onStateChange={(key, value) => setCount(Number(value))}
  style={{flex: 1}}
/>;
```

## Controla las llamadas al host y la navegación

Incluye los nombres de las funciones del host permitidas en `hostFunctions`
y controla `onHostCall`. Las llamadas al host son unidireccionales (envía
los resultados de vuelta mediante `state`), se ejecutan únicamente en rutas
confiables, pasan argumentos estructurados como cadenas JSON y se registran
una vez por nombre en todo el proceso:

<!-- snippet: skip -->

```tsx
<AetherHost
  source="https://example.com/checkout"
  trust="trusted"
  hostFunctions={['shop.applyCoupon']}
  onHostCall={(name, args) => {
    if (name === 'shop.applyCoupon') {
      applyCoupon(args.code);
    }
  }}
  onNavigate={(url) => navigation.push('Aether', {url})}
  style={{flex: 1}}
/>
```

Sin `onNavigate`, la superficie carga los enlaces de navegación relativos en
el mismo lugar.

## Compila desde una copia del repositorio

Para compilar el paquete y la app de ejemplo desde una copia local del
repositorio de Aether, prepara primero los SDK nativos:

```bash
cd bindings/react_native
python3 scripts/stage_native_sdk.py --platform android --build
python3 scripts/stage_native_sdk.py --platform ios --build
npm install && npm pack
example/setup.sh aetherux-react-native-*.tgz
```

Pasa `--lean` junto con `--build` cuando tus superficies usen expresiones
declarativas sin scripts imperativos; omitir el motor de JavaScript
integrado reduce el tamaño de descarga comprimido entre 1.5 y 1.7 MB
aproximadamente.

## Próximos pasos

*   Transmite respuestas de agentes en vivo dentro de `AetherHost` en
    [Transmitir superficies A2UI en vivo](a2ui).
*   Configura callbacks del host en todas las plataformas en
    [Funciones del host](host_functions).
