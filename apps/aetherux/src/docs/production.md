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
title: "Production and CDN"
layout: "default"
---

You can deploy precompiled Aether distributions to Google Cloud Storage (GCS), Amazon S3, Cloudflare R2, or any HTTP web server behind a content delivery network (CDN).

## Build a production distribution

Run `bin/aether build` in production mode to compile your routes, design tokens, and static assets:

```bash
bin/aether build --mode production
```

The compiler writes the production bundle to `dist/`:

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
└── bundle.bin                        # Precompiled UI bundle for native mobile clients
```

## Host under a sub-path

A static host often serves your app from a folder rather than the domain root,
such as `https://example.com/apps/demo/`. Set `base_path` so every page links
its routes and loads its assets from there, and set `url_style` to `"html"` when
the host serves plain files without rewriting `/studio` to `studio.html`:

```json
{
  "base_path": "/apps/demo",
  "url_style": "html"
}
```

To build one app for several hosts, pass the values to the build instead:

```bash
bin/aether build --mode production --base-path=/apps/demo --url-style=html
```

With these settings:

*   Each page's links point at `/apps/demo/<route>.html`, and its scripts,
    stylesheets, and images load from under `/apps/demo/`. Links work without
    JavaScript and for crawlers.
*   The page carries `sys.base_path` and `sys.url_style`. The web runtime
    resolves routes computed at runtime, such as `router.push(item.route)`, the
    same way.
*   Native clients fetch `/apps/demo/<route>.pb` directly. Each static
    `<route>.pb` carries `base_path`, so a client that opens a page from the
    host also finds the app's other routes, styles, and tokens. Android, iOS,
    macOS, and Flutter share one `.pb` per route; each fetches only the design
    tokens of the platform it runs on.
*   A directory route, such as `/docs`, is written as both `docs/index.html` and
    `docs.html` (and `.pb`), so it resolves without server rewrites.

Native clients always request the explicit `.pb` file, and the web runtime
fetches a page at the URL the address bar shows (`.html` with
`"url_style": "html"`). `aether_server` accepts the same URLs and renders the
route, so a build made for a static host also works behind the server. Behind a
server, keep the default `"url_style": "clean"` so the address bar shows
`/apps/demo/studio`.

## Recommended cache-control policies

Configure your CDN or object storage bucket with the following `Cache-Control` headers for each asset category:

| Asset path pattern | Recommended `Cache-Control` header | Reason |
| :--- | :--- | :--- |
| `/_aether/scripts/**`, `/_aether/styles/**` | `public, max-age=31536000, immutable` | Filenames include content hashes that change whenever file contents change. |
| `/images/**`, `**/*.{png,svg,webp,ico}` | `public, max-age=86400, stale-while-revalidate=604800` | Static media assets benefit from 1-day browser caching with background revalidation. |
| `**/*.html`, `**/*.json` | `public, max-age=300, must-revalidate` | Route entrypoints and manifests use short TTLs so deployments roll out quickly. |

## Deploy to Google Cloud Storage

Use `gcloud storage` to synchronize `dist/` to your bucket and apply the recommended cache headers:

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

## Content Security Policy on static hosts

Every HTML file in `dist/` embeds its own Content Security Policy in a `<meta http-equiv="Content-Security-Policy">` tag, so static storage buckets and CDNs enforce the policy without custom header rules:

```text
script-src 'self' [import-map origins] 'sha256-…' …; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'; trusted-types aether
```

Keep the following guidelines in mind when configuring your CDN or reverse proxy:

* **Per-page inline hashes**: The SHA-256 hashes in the `<meta>` tag match that specific page's inline scripts and change whenever the page is rebuilt. Never copy a CSP string from one HTML file to another.
* **Avoid conflicting CDN `Content-Security-Policy` headers**: Browsers enforce the intersection of all CSP policies present on a response. Adding a generic `Content-Security-Policy` response header at the CDN without the page's SHA-256 script hashes will block the page's inline initialization scripts.
* **Frame embedding controls**: Because `<meta>` CSP tags don't support `frame-ancestors`, set `X-Frame-Options: SAMEORIGIN` (or a `Content-Security-Policy: frame-ancestors 'self'` header) at your CDN if you want to restrict iframe embedding.

## Nginx configuration

When serving `dist/` from Nginx, enable compression, set long-term caching on `/_aether/` assets, and configure clean URL rewrites:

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
