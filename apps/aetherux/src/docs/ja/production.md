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
title: "本番環境へのデプロイ"
layout: "default"
---

事前コンパイルされた Aether ディストリビューションは、Google Cloud Storage（GCS）、Amazon S3、Cloudflare R2、またはコンテンツ デリバリー ネットワーク（CDN）配下の任意の HTTP ウェブサーバーにデプロイできます。

## 本番環境用ディストリビューションのビルド

本番モードで `bin/aether build` を実行し、ルート、デザイントークン、静的アセットをコンパイルします。

```bash
bin/aether build --mode production
```

コンパイラは本番用バンドルを `dist/` に出力します。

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

## 推奨されるキャッシュ制御ポリシー

CDN またはオブジェクト ストレージ バケットで、アセットのカテゴリごとに次の `Cache-Control` ヘッダーを設定します。

| アセットのパスパターン | 推奨される `Cache-Control` ヘッダー | 理由 |
| :--- | :--- | :--- |
| `/_aether/scripts/**`、`/_aether/styles/**` | `public, max-age=31536000, immutable` | ファイル名にコンテンツ ハッシュが含まれており、ファイルの内容が変わるたびにハッシュも変わるためです。 |
| `/images/**`、`**/*.{png,svg,webp,ico}` | `public, max-age=86400, stale-while-revalidate=604800` | 静的メディア アセットには、1 日のブラウザ キャッシュとバックグラウンドでの再検証の組み合わせが適しています。 |
| `**/*.html`、`**/*.json` | `public, max-age=300, must-revalidate` | ルートのエントリポイントとマニフェストには短い TTL を設定し、デプロイが迅速に反映されるようにします。 |

## Google Cloud Storage へのデプロイ

`gcloud storage` を使用して `dist/` をバケットに同期し、推奨されるキャッシュ ヘッダーを適用します。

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

## 静的ホストでのコンテンツ セキュリティ ポリシー（CSP）

`dist/` 内のすべての HTML ファイルには `<meta http-equiv="Content-Security-Policy">` タグ内に独自のコンテンツ セキュリティ ポリシーが埋め込まれているため、静的ストレージ バケットや CDN でカスタム ヘッダー ルールを設定しなくてもポリシーが適用されます。

```text
script-src 'self' [import-map origins] 'sha256-…' …; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'; trusted-types aether
```

CDN やリバース プロキシを設定する際は、次の点に注意してください。

* **ページごとのインライン ハッシュ**: `<meta>` タグ内の SHA-256 ハッシュは、そのページ固有のインライン スクリプトに対応しており、ページが再ビルドされるたびに変わります。ある HTML ファイルの CSP 文字列を別の HTML ファイルにコピーしないでください。
* **競合する CDN の `Content-Security-Policy` ヘッダーを避ける**: ブラウザはレスポンスに含まれるすべての CSP ポリシーの積集合（共通部分）を適用します。ページの SHA-256 スクリプト ハッシュを含まない汎用的な `Content-Security-Policy` レスポンス ヘッダーを CDN で追加すると、ページのインライン初期化スクリプトがブロックされます。
* **フレーム埋め込みの制御**: `<meta>` による CSP タグは `frame-ancestors` をサポートしていないため、iframe への埋め込みを制限したい場合は CDN で `X-Frame-Options: SAMEORIGIN`（または `Content-Security-Policy: frame-ancestors 'self'` ヘッダー）を設定してください。

## Nginx の設定

Nginx から `dist/` を配信する場合は、圧縮を有効にし、`/_aether/` アセットに長期キャッシュを設定して、クリーン URL のリライトを構成します。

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
