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
title: "CDN と静的ホストにデプロイする"
sidebar_title: "CDN と静的ホストにデプロイする"
description: "本番環境用の静的バンドルをビルドし、GCS、S3、R2、または Nginx のサブパス配下でホストして、Cache-Control ヘッダーと Content Security Policy ヘッダーを設定します。"
layout: "default"
---

`aether build --mode production` は、
ルート、デザイントークン、静的アセットを自己完結型の
`dist/` ディレクトリにコンパイルします。この
ディレクトリは、Google Cloud Storage（GCS）、
Amazon S3、Cloudflare R2、または CDN 配下の
任意の HTTP リバースプロキシに直接デプロイできます。
ライブ SSE やサーバー RPC を使用しない限り、動的な
オリジンサーバーは不要です。

## 本番環境用ディストリビューションをビルドする

```bash
aether build --mode production
```

バンドラーは、ウェブブラウザ向けの事前レンダリング済み
HTML、ネイティブの無線（OTA）アップデート用の `.pb`
ペイロード、モバイルのオフラインコールドスタート用の
`bundle.bin` を出力します。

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

## サブパス配下でホストする

`/studio` を `studio.html` に書き換えない通常の
ファイルバケット上で、
`https://example.com/apps/demo/` のような
サブパスからホストする場合は、
`aether_app_config.json` に
`base_path` と `"url_style": "html"` を
設定します。

```json
{
  "base_path": "/apps/demo",
  "url_style": "html"
}
```

または、ビルド時に対象環境ごとに上書きします。

```bash
aether build --mode production --base-path=/apps/demo --url-style=html
```

サブパスと URL の設定は、クライアントに次のように
影響します。

*   **静的リンクとアセット**: HTML リンクは
    `/apps/demo/<route>.html` を指し、
    スクリプト、スタイルシート、画像は JavaScript や
    サーバー側の書き換えなしで `/apps/demo/` 配下から
    読み込まれます。`/docs` のようなディレクトリ
    ルートは、`docs/index.html` と
    `docs.html` の両方（および `.pb`）を出力します。
*   **動的ナビゲーション**: 各ページに
    `sys.base_path` と
    `sys.url_style` が埋め込まれるため、
    `router.push(item.route)` のような
    ランタイム呼び出しは対応するサブパスと `.html`
    サフィックスに解決されます。
*   **ネイティブ OTA 取得**: Android、iOS、
    macOS、Flutter クライアントは
    `/apps/demo/<route>.pb` を直接取得して
    ルートごとに 1 つの `.pb` を共有し、各自の
    プラットフォーム用のデザイントークンのみを
    ダウンロードします。
*   **`aether server` の背後で運用する場合**:
    ブラウザのアドレスバーに `/apps/demo/studio`
    が表示されるよう、デフォルトの
    `"url_style": "clean"` を維持してください。
    `aether server` はクリーン URL と
    `.html` URL の両方を受け付けます。

## Cache-Control ポリシー

ファイル名にコンテンツハッシュが含まれるかどうかに
応じて、`Cache-Control` の TTL を設定します。

| アセットパスのパターン | `Cache-Control` ヘッダー | 理由 |
| :--- | :--- | :--- |
| `/_aether/scripts/**`, `/_aether/styles/**` | `public, max-age=31536000, immutable` | ファイル名にコンテンツハッシュが埋め込まれており、内容が変わるたびにファイル名も変わるためです。 |
| `/images/**`, `**/*.{png,svg,webp,ico}` | `public, max-age=86400, stale-while-revalidate=604800` | ハッシュなしのメディアを 1 日間キャッシュし、7 日間はバックグラウンドで再検証します。 |
| `**/*.html`, `**/*.pb`, `**/*.json` | `public, max-age=300, must-revalidate` | 5 分間の短い TTL により、新しいルート HTML、`.pb` レイアウト、マニフェストを迅速にロールアウトします。 |

## Google Cloud Storage にデプロイする

`gcloud storage` で `dist/` を同期し、
カテゴリごとにキャッシュヘッダーを設定します。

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

## 静的ホストでの Content Security Policy

生成されるすべての HTML ページには独自の `<meta
http-equiv="Content-Security-Policy">`
タグが埋め込まれるため、オブジェクトストレージの
バケットはカスタム CDN ルールなしで厳格なスクリプト
ハッシュと Trusted Types を適用できます。

```text
script-src 'self' [import-map origins] 'sha256-…'; worker-src 'self' blob:; object-src 'none'; base-uri 'none'; require-trusted-types-for 'script'; trusted-types aether
```

*   **ページごとの SHA-256 ハッシュ**: 各 HTML
    ファイルは自身のインラインブートストラップ
    スクリプトをハッシュ化します。ある HTML ページの
    CSP 文字列を別のページにコピーしないでください。
*   **CDN で `script-src` を上書きしない**:
    ブラウザはレスポンス上のすべての CSP ポリシーの
    積集合を適用します。ページの SHA-256 ハッシュを
    含まない汎用的な `Content-Security-Policy`
    ヘッダーを CDN で追加すると、インライン初期化が
    ブロックされます。
*   **iframe フレーム埋め込みの制限**: `<meta>` の
    CSP タグでは `frame-ancestors` が無視されるため、
    クリックジャッキング対策が必要な場合は CDN で
    `Content-Security-Policy: frame-ancestors 'self'`
    （または `X-Frame-Options: SAMEORIGIN`）を
    設定してください。

## Nginx リバースプロキシ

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

## 次のステップ

*   [サーバーを設定する](server): 動的な HTTP/2 +
    SSE を実行するか、C-ABI FFI 経由で Aether を
    インプロセスに埋め込みます。
*   [実験を実行する](experimentation): CDN
    エッジで A/B バリアントをルーティングするか、
    レイアウト内でフィーチャーフラグを評価します。
*   [CLI リファレンス](cli):
    `aether build` と
    `--distribution store` のすべてのフラグを
    確認します。
