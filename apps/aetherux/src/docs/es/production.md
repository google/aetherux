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
title: "Desplegar en CDN y hosts estáticos"
sidebar_title: "Desplegar en CDN y hosts estáticos"
description: "Compila paquetes estáticos de producción, alójalos en subrutas en GCS, S3, R2 o Nginx y configura los encabezados Cache-Control y Content Security Policy."
layout: "default"
---

`aether build --mode production` compila rutas, tokens de diseño y
recursos estáticos en un directorio `dist/` autónomo que se despliega
directamente en Google Cloud Storage (GCS), Amazon S3, Cloudflare R2 o
cualquier proxy inverso HTTP detrás de una CDN, sin necesidad de un
servidor de origen dinámico a menos que uses SSE en vivo o RPCs de
servidor.

## Compilar una distribución de producción

```bash
aether build --mode production
```

El empaquetador genera HTML prerrenderizado para navegadores web, cargas
útiles `.pb` para actualizaciones nativas inalámbricas (OTA) y
`bundle.bin` para inicios en frío sin conexión en dispositivos móviles:

```text
dist/
├── _aether/
│   ├── scripts/
│   │   ├── aether.<hash>.js          # Minified Direct-DOM web runtime
│   │   ├── sandbox_runner.<tag>.js   # Isolated runner for untrusted iframes
│   │   └── routes/                   # Content-hashed route scripts (<route>.<hash>.js)
│   ├── styles/                       # Compiled CSS and design token stylesheets
│   └── docs/                         # Documentation search index and static assets
├── images/                           # Static images, illustrations, and icons
├── index.html                        # Pre-rendered HTML for the root route
├── <route>.pb                        # Per-route Protocol Buffer payloads for native OTA
└── bundle.bin                        # Precompiled offline UI bundle for mobile clients
```

## Alojar en una subruta

Al alojar desde una subruta como `https://example.com/apps/demo/` en un
bucket de archivos simple que no reescribe `/studio` a `studio.html`,
configura `base_path` y `"url_style": "html"` en
`aether_app_config.json`:

```json
{
  "base_path": "/apps/demo",
  "url_style": "html"
}
```

O bien, reemplázalos según el entorno de destino en tiempo de compilación:

```bash
aether build --mode production --base-path=/apps/demo --url-style=html
```

Cómo afectan las opciones de subruta y URL a los clientes:

*   **Enlaces y recursos estáticos**: Los enlaces HTML apuntan a
    `/apps/demo/<route>.html`, y los scripts, las hojas de estilo y las
    imágenes se cargan bajo `/apps/demo/` sin JavaScript ni reescrituras
    del servidor. Las rutas de directorio como `/docs` generan tanto
    `docs/index.html` como `docs.html` (además de `.pb`).
*   **Navegación dinámica**: Cada página integra `sys.base_path` y
    `sys.url_style`, por lo que las llamadas en tiempo de ejecución como
    `router.push(item.route)` se resuelven con la subruta correspondiente
    y el sufijo `.html`.
*   **Descargas nativas OTA**: Los clientes de Android, iOS, macOS y
    Flutter obtienen `/apps/demo/<route>.pb` directamente y comparten un
    archivo `.pb` por ruta, descargando únicamente los tokens de diseño de
    su propia plataforma.
*   **Detrás de `aether server`**: Mantén el valor predeterminado
    `"url_style": "clean"` para que la barra de direcciones del navegador
    muestre `/apps/demo/studio`; `aether server` acepta tanto URLs limpias
    como con extensión `.html`.

## Políticas de Cache-Control

Ajusta los TTL de `Cache-Control` según si los nombres de archivo incluyen
hashes de contenido:

| Patrón de ruta del recurso | Encabezado `Cache-Control` | Motivo |
| :--- | :--- | :--- |
| `/_aether/scripts/**`, `/_aether/styles/**` | `public, max-age=31536000, immutable` | Los nombres de archivo incluyen hashes de contenido que cambian cada vez que cambia el contenido. |
| `/images/**`, `**/*.{png,svg,webp,ico}` | `public, max-age=86400, stale-while-revalidate=604800` | Los archivos multimedia sin hash se almacenan en caché durante 1 día con revalidación en segundo plano de 7 días. |
| `**/*.html`, `**/*.pb`, `**/*.json` | `public, max-age=300, must-revalidate` | Un TTL breve de 5 minutos despliega rápidamente el nuevo HTML de rutas, los diseños `.pb` y los manifiestos. |

## Desplegar en Google Cloud Storage

Sincroniza `dist/` con `gcloud storage` y define los encabezados de caché
por categoría:

```bash
# 1. Sync distribution files
gcloud storage rsync -r -d ./dist gs://my-aether-app-bucket/

# 2. Cache content-hashed scripts and stylesheets for 1 year
gcloud storage objects update \
  "gs://my-aether-app-bucket/_aether/scripts/**" \
  "gs://my-aether-app-bucket/_aether/styles/**" \
  --cache-control="public, max-age=31536000, immutable"

# 3. Cache unhashed images for 1 day with background revalidation
gcloud storage objects update \
  "gs://my-aether-app-bucket/images/**" \
  "gs://my-aether-app-bucket/**/*.png" \
  "gs://my-aether-app-bucket/**/*.svg" \
  "gs://my-aether-app-bucket/**/*.webp" \
  "gs://my-aether-app-bucket/**/*.ico" \
  --cache-control="public, max-age=86400, stale-while-revalidate=604800"

# 4. Cache HTML, Protocol Buffer routes, and JSON manifests for 5 minutes
gcloud storage objects update \
  "gs://my-aether-app-bucket/**/*.html" \
  "gs://my-aether-app-bucket/**/*.pb" \
  "gs://my-aether-app-bucket/**/*.json" \
  --cache-control="public, max-age=300, must-revalidate"
```

## Content Security Policy en hosts estáticos

Cada página HTML generada incluye su propia etiqueta `<meta
http-equiv="Content-Security-Policy">` para que los buckets de
almacenamiento de objetos apliquen hashes de scripts estrictos y Trusted
Types sin reglas personalizadas en la CDN:

```text
script-src 'self' [import-map origins] 'sha256-…'; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'; trusted-types aether
```

*   **Hashes SHA-256 por página**: Cada archivo HTML calcula el hash de su
    propio script de arranque en línea; nunca copies una cadena CSP de una
    página HTML a otra.
*   **Evita sobrescribir `script-src` en la CDN**: Los navegadores aplican
    la intersección de todas las políticas CSP presentes en una respuesta.
    Agregar un encabezado `Content-Security-Policy` genérico en la CDN sin
    los hashes SHA-256 de la página bloquea la inicialización en línea.
*   **Restricción de inserción en iframes**: Dado que las etiquetas
    `<meta>` de CSP ignoran `frame-ancestors`, configura
    `Content-Security-Policy: frame-ancestors 'self'` (o
    `X-Frame-Options: SAMEORIGIN`) en la CDN cuando necesites protección
    contra clickjacking.

## Proxy inverso con Nginx

```nginx
server {
    listen 80;
    server_name app.example.com;
    root /var/www/aether/dist;

    gzip on;
    gzip_types application/json text/css text/javascript application/octet-stream;

    location ~* ^/_aether/(scripts|styles)/ {
        expires 1y;
        add_header Cache-Control "public, immutable";
    }

    location ~* \.(png|jpg|jpeg|svg|webp|avif|gif|ico)$ {
        expires 1d;
        add_header Cache-Control "public, max-age=86400, stale-while-revalidate=604800";
    }

    location / {
        try_files $uri $uri.html $uri/index.html /index.html =404;
    }
}
```

## Siguientes pasos

*   [Configurar el servidor](server): Ejecuta HTTP/2 + SSE dinámicos o
    integra Aether en proceso mediante FFI C-ABI.
*   [Ejecutar experimentos](experimentation): Enruta variantes A/B en el
    borde de la CDN o evalúa marcas de funciones en los diseños.
*   [Referencia de la CLI](cli): Consulta todas las marcas de
    `aether build` y `--distribution store`.
