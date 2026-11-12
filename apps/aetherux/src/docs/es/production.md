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
title: "Despliegue en producción"
layout: "default"
---

Puedes desplegar distribuciones precompiladas de Aether en Google Cloud Storage (GCS), Amazon S3, Cloudflare R2 o cualquier servidor web HTTP detrás de una red de distribución de contenidos (CDN).

## Compilar una distribución de producción

Ejecuta `bin/aether build` en modo de producción para compilar tus rutas, tokens de diseño y recursos estáticos:

```bash
bin/aether build --mode production
```

El compilador escribe el paquete de producción en `dist/`:

```text
dist/
├── _aether/
│   ├── scripts/
│   │   ├── aether.<hash>.js          # Minified web client runtime
│   │   ├── sandbox_runner.<tag>.js   # Static runner for untrusted sandbox iframes
│   │   └── routes/                   # Content-hashed route scripts (<route>.<hash>.js)
│   ├── styles/                       # Compiled CSS and design token stylesheets
│   └── docs/                         # Documentation search index and static assets
├── images/                           # Static images, illustrations, and icons
├── index.html                        # Pre-rendered HTML page for the root route
└── bundle.bin                        # Precompiled UI bundle for mobile clients
```

## Políticas de control de caché recomendadas

Configura tu CDN o bucket de almacenamiento de objetos con los siguientes encabezados `Cache-Control` para cada categoría de recursos:

| Patrón de ruta del recurso | Encabezado `Cache-Control` recomendado | Motivo |
| :--- | :--- | :--- |
| `/_aether/scripts/**`, `/_aether/styles/**` | `public, max-age=31536000, immutable` | Los nombres de archivo incluyen hashes de contenido que cambian cada vez que se modifica el archivo. |
| `/images/**`, `**/*.{png,svg,webp,ico}` | `public, max-age=86400, stale-while-revalidate=604800` | Los recursos multimedia estáticos se benefician de una caché de navegador de 1 día con revalidación en segundo plano. |
| `**/*.html`, `**/*.json` | `public, max-age=300, must-revalidate` | Los puntos de entrada de rutas y los manifiestos utilizan TTL cortos para que los despliegues se propaguen rápidamente. |

## Desplegar en Google Cloud Storage

Usa `gcloud storage` para sincronizar `dist/` con tu bucket y aplicar los encabezados de caché recomendados:

```bash
# 1. Synchronize distribution files
gcloud storage rsync -r -d ./dist gs://my-aether-app-bucket/

# 2. Set immutable caching for content-hashed scripts and stylesheets (1 year)
gcloud storage objects update "gs://my-aether-app-bucket/_aether/scripts/**" "gs://my-aether-app-bucket/_aether/styles/**" \
  --cache-control="public, max-age=31536000, immutable"

# 3. Set 1-day caching with background revalidation for static images
gcloud storage objects update "gs://my-aether-app-bucket/images/**" "gs://my-aether-app-bucket/**/*.png" "gs://my-aether-app-bucket/**/*.svg" "gs://my-aether-app-bucket/**/*.webp" "gs://my-aether-app-bucket/**/*.ico" \
  --cache-control="public, max-age=86400, stale-while-revalidate=604800"

# 4. Set 5-minute caching for HTML entrypoints and JSON manifests
gcloud storage objects update "gs://my-aether-app-bucket/**/*.html" "gs://my-aether-app-bucket/**/*.json" \
  --cache-control="public, max-age=300, must-revalidate"
```

## Política de seguridad de contenido (CSP) en alojamientos estáticos

Cada archivo HTML en `dist/` incorpora su propia Política de seguridad de contenido en una etiqueta `<meta http-equiv="Content-Security-Policy">`, por lo que los buckets de almacenamiento estático y las CDN aplican la política sin necesidad de reglas de encabezados personalizadas:

```text
script-src 'self' [import-map origins] 'sha256-…' …; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'; trusted-types aether
```

Ten en cuenta las siguientes pautas al configurar tu CDN o proxy inverso:

* **Hashes en línea por página**: los hashes SHA-256 de la etiqueta `<meta>` coinciden con los scripts en línea específicos de esa página y cambian cada vez que se vuelve a compilar la página. Nunca copies una cadena CSP de un archivo HTML a otro.
* **Evita encabezados `Content-Security-Policy` conflictivos en la CDN**: los navegadores aplican la intersección de todas las políticas CSP presentes en una respuesta. Si agregas un encabezado de respuesta `Content-Security-Policy` genérico en la CDN sin los hashes SHA-256 de los scripts de la página, se bloquearán los scripts de inicialización en línea de la página.
* **Controles de inserción en marcos (frames)**: dado que las etiquetas CSP `<meta>` no admiten `frame-ancestors`, configura `X-Frame-Options: SAMEORIGIN` (o un encabezado `Content-Security-Policy: frame-ancestors 'self'`) en tu CDN si deseas restringir la inserción en iframes.

## Configuración de Nginx

Al servir `dist/` desde Nginx, habilita la compresión, configura el almacenamiento en caché a largo plazo en los recursos de `/_aether/` y define reglas de reescritura para URL limpias:

```nginx
server {
    listen 80;
    server_name app.example.com;
    root /var/www/aether/dist;

    # Enable Gzip compression for JSON, CSS, and JS
    gzip on;
    gzip_types application/json text/css text/javascript application/octet-stream;

    # Immutable content-hashed static assets (1 year)
    location ~* ^/_aether/(scripts|styles)/ {
        expires 1y;
        add_header Cache-Control "public, immutable";
    }

    # Static unhashed images and media (1 day + stale-while-revalidate)
    location ~* \.(png|jpg|jpeg|svg|webp|avif|gif|ico)$ {
        expires 1d;
        add_header Cache-Control "public, max-age=86400, stale-while-revalidate=604800";
    }

    # Route fallback for clean URLs
    location / {
        try_files $uri $uri.html $uri/index.html /index.html =404;
    }
}
```
