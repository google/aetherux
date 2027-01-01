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
title: "Deploy to CDN and static hosts"
sidebar_title: "Deploy to CDN and static hosts"
description: "Build static production bundles, host under sub-paths on GCS, S3, R2, or Nginx, and configure Cache-Control and Content Security Policy headers."
layout: "default"
---

`aether build --mode production` compiles routes, design tokens, and static
assets into a self-contained `dist/` directory that deploys directly to Google
Cloud Storage (GCS), Amazon S3, Cloudflare R2, or any HTTP reverse proxy behind
a CDN—no dynamic origin server required unless you use live SSE or server RPCs.

## Build a production distribution

```bash
aether build --mode production
```

The bundler emits pre-rendered HTML for web browsers, `.pb` payloads for
over-the-air native updates, and `bundle.bin` for offline mobile cold starts:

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

## Host under a sub-path

When hosting from a sub-path such as `https://example.com/apps/demo/` on a plain
file bucket that doesn't rewrite `/studio` to `studio.html`, set `base_path` and
`"url_style": "html"` in `aether_app_config.json`:

```json
{
  "base_path": "/apps/demo",
  "url_style": "html"
}
```

Or override them per target environment at build time:

```bash
aether build --mode production --base-path=/apps/demo --url-style=html
```

How sub-path and URL settings affect clients:

*   **Static links and assets**: HTML links point to `/apps/demo/<route>.html`,
    and scripts, stylesheets, and images load under `/apps/demo/` without
    JavaScript or server rewrites. Directory routes like `/docs` emit both
    `docs/index.html` and `docs.html` (plus `.pb`).
*   **Dynamic navigation**: Each page embeds `sys.base_path` and
    `sys.url_style`, so runtime calls like `router.push(item.route)` resolve to
    the matching sub-path and `.html` suffix.
*   **Native OTA fetches**: Android, iOS, macOS, and Flutter clients fetch
    `/apps/demo/<route>.pb` directly and share one `.pb` per route, downloading
    only their own platform's design tokens.
*   **Behind `aether server`**: Keep the default `"url_style": "clean"` so the
    browser address bar shows `/apps/demo/studio`; `aether server` accepts both
    clean and `.html` URLs.

## Cache-Control policies

Match `Cache-Control` TTLs to whether filenames carry content hashes:

| Asset path pattern | `Cache-Control` header | Why |
| :--- | :--- | :--- |
| `/_aether/scripts/**`, `/_aether/styles/**` | `public, max-age=31536000, immutable` | Filenames embed content hashes that change whenever contents change. |
| `/images/**`, `**/*.{png,svg,webp,ico}` | `public, max-age=86400, stale-while-revalidate=604800` | Unhashed media caches for 1 day with 7-day background revalidation. |
| `**/*.html`, `**/*.pb`, `**/*.json` | `public, max-age=300, must-revalidate` | Short 5-minute TTL rolls out new route HTML, `.pb` layouts, and manifests quickly. |

## Deploy to Google Cloud Storage

Synchronize `dist/` with `gcloud storage` and set per-category cache headers:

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

## Content Security Policy on static hosts

Every generated HTML page embeds its own `<meta
http-equiv="Content-Security-Policy">` tag so object storage buckets enforce
strict script hashes and Trusted Types without custom CDN rules:

```text
script-src 'self' [import-map origins] 'sha256-…'; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'; trusted-types aether
```

*   **Per-page SHA-256 hashes**: Each HTML file hashes its own inline bootstrap
    script; never copy a CSP string from one HTML page to another.
*   **Avoid overriding `script-src` at the CDN**: Browsers enforce the
    intersection of all CSP policies on a response. Adding a generic CDN
    `Content-Security-Policy` header without the page's SHA-256 hashes blocks
    inline initialization.
*   **CORS for untrusted `.sandbox.js` route scripts**: Untrusted routes execute
    inside an opaque (`null`-origin) sandboxed iframe that dynamically
    `import()`s `/_aether/scripts/routes/*.sandbox.js`. Even when the host page
    and assets share the same origin, browsers treat `null` as cross-origin, so
    serve `*.sandbox.js` with `Access-Control-Allow-Origin: *`.
*   **Restricting iframe framing**: Because `<meta>` CSP tags ignore
    `frame-ancestors`, set `Content-Security-Policy: frame-ancestors 'self'` (or
    `X-Frame-Options: SAMEORIGIN`) at the CDN when you need clickjacking
    protection.

## Nginx reverse proxy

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

## What's next

*   [Configure the server](server): Run dynamic HTTP/2 + SSE or embed Aether
    in-process via C-ABI FFI.
*   [Run experiments](experimentation): Route A/B variants at the CDN edge or
    evaluate feature flags in layouts.
*   [CLI reference](cli): Full flags for `aether build` and `--distribution
    store`.
