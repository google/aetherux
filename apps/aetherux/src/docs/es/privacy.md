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
title: "Aviso de privacidad"
sidebar_title: "Privacidad"
layout: "default"
---

AetherUX es un framework de interfaz de usuario multiplataforma de código
abierto y una herramienta para desarrolladores: ejecuta lecciones interactivas
incluidas y abre aplicaciones que los desarrolladores están creando desde sus
propios servidores de desarrollo. No tiene cuentas de usuario ni analíticas o
telemetría, y no recopila, vende ni comparte datos personales.

> **Nota:** AetherUX es un proyecto de código abierto bajo la licencia Apache
> 2.0. No es un producto de Google con soporte oficial.

## Qué permanece en tu dispositivo

De forma predeterminada, la aplicación AetherUX ejecuta lecciones interactivas y
documentación incluidas localmente en tu dispositivo.

Cuando usas AetherUX como host de desarrollo para previsualizar aplicaciones, la
aplicación almacena la siguiente información únicamente en tu dispositivo:

*   Las URL de servidores de desarrollo recientes que hayas abierto mediante un
    código QR o entrada manual.
*   Si cada origen se abrió en modo de confianza o en modo aislado (sandbox).
*   Los permisos de dispositivo por origen que hayas aprobado.
*   El estado local guardado por cada origen abierto.

Seleccionar **Forget opened apps** en el menú de desarrollador, o desinstalar
AetherUX, elimina todos los datos almacenados localmente.

## Qué se envía y a dónde

Cuando abres una aplicación escaneando un código QR o introduciendo la dirección
de un servidor, AetherUX se conecta directamente a ese servidor de desarrollo y
a los servidores a los que esa aplicación llame.

*   Esos servidores pertenecen al desarrollador de la aplicación que elegiste
    abrir, no a AetherUX. Una aplicación abierta de este modo puede enviar
    diagnósticos, como errores y registros, a su propio servidor de desarrollo.
*   Cada aplicación que abres obtiene su propio almacenamiento y sus propias
    cookies aisladas. No puede leer los datos de AetherUX ni los de otra
    aplicación.

## Cámara, portapapeles y ubicación

*   **Cámara**: AetherUX utiliza la cámara en tu dispositivo para escanear
    códigos QR de desarrollo y para ejecutar lecciones interactivas de vista
    previa de cámara. Los fotogramas utilizados para escanear códigos QR se
    procesan en el dispositivo y no se envían a ningún lugar.
*   **Consentimiento por origen**: Cualquier aplicación que abras te pide
    permiso antes de usar la cámara, leer el portapapeles o solicitar tu
    ubicación, y puedes rechazar o revocar el acceso en cualquier momento.

## Enlaces en `aetherux.dev`

*   Un enlace como `https://aetherux.dev/open#...` lleva la dirección del
    servidor de desarrollo después del fragmento `#`, el cual tu navegador no
    envía a `aetherux.dev`.
*   Las páginas de `aetherux.dev` no cargan recursos de otros sitios ni ejecutan
    analíticas. Como cualquier sitio web estático, su alojamiento (GitHub Pages)
    puede conservar registros estándar del servidor, como direcciones IP.

## Preguntas

Abre una incidencia en
[github.com/google/aetherux](https://github.com/google/aetherux/issues).
