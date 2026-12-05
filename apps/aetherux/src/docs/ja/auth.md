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
title: "認証"
sidebar_title: "認証"
description: "生の認証情報を公開することなく、クライアントの CredentialProvider アダプター、server.auth 検証、保護されたルート、読み取り専用の sys.auth 状態を設定します。"
layout: "default"
---

Aether は、ホストアプリのプラットフォーム固有の
`CredentialProvider` 内に保持され、状態、CEL、
スクリプト、ログ、`$event` には決して入らない**認証情報**と、
読み取り専用の**アカウント表示状態**
（`sys.auth.{status, account, accounts}`）
を分離します。`auth` またはエンドポイントポリシーなしで
認証 API を使用すると、警告 `AE2117` が出力されます。

## `auth` とエンドポイントポリシーを設定する

`aether_app_config.json` で、デフォルトの認証情報
モード（`"cookie"`、`"bearer"`、または
`"session"`）、認証情報の送信を許可する追加オリジン、
エンドポイントごとの上書き設定を宣言します（`login_route`
のデフォルトは `/login` です）。

```json
{
  "auth": {
    "mode": "bearer",
    "origins": ["https://api.example.com"],
    "login_route": "/signin"
  },
  "endpoints": {
    "/api/profile": { "auth": "bearer" },
    "/api/public/*": { "auth": "none" }
  }
}
```

認証情報の付与ルールは次のとおりです。

*   **信頼されたルートと許可リスト登録済みオリジンのみ**:
    認証情報が付与されるのは、信頼されたルート
    （`sandbox.trusted_routes`）上で、
    エンドポイントの `auth` が `"none"` ではなく、かつ
    URL がアプリのオリジンまたは `auth.origins` に
    一致する場合のみです。信頼されていないルート、
    アセットの読み込み、スクリプトの `http.fetch`
    呼び出しには、認証情報は一切付与されません。
*   **シングルフライトの `401` リフレッシュ**: HTTP
    `401` または gRPC `UNAUTHENTICATED` が
    返された場合、クライアントは
    `CredentialProvider.refresh` 呼び出しを
    1 回にまとめて実行し、1 度だけ再試行します。
    リフレッシュに失敗すると、`sys.auth.status` が
    `"signed_out"` になり、保護された
    ナビゲーションでは `errors.401` または
    `/login` が描画されます。

## 認証状態の読み取りとアクションの実行

| ダイアレクト | 状態の読み取り（`status`、`account`、`accounts`） | アクション（`signIn`、`signOut`、`switchAccount`） |
| :--- | :--- | :--- |
| **Compose** | `val (status, account, accounts) = rememberAuth()` | `Aether.auth.signIn(...)`, `Aether.auth.signOut()` |
| **SwiftUI** | `@Environment(\.aetherAuth) private var auth` | `auth.signIn(...)`, `auth.signOut()` |
| **JSX** | `const { status, account, accounts, signIn, signOut, switchAccount } = useAuth()` | `signIn({ hint })`, `signOut()`, `switchAccount(id)` |
| **Flutter** | `final auth = useAuth()` | `auth.signIn(...)`, `auth.signOut()` |

*   **`sys.auth.status` の値**:
    `"signed_in"`、`"signed_out"`、または
    `"unknown"` です。`"unknown"` は読み込み中
    として扱ってください（ログイン画面へリダイレクトする
    のではなくスケルトンを表示します。SSR ウェブページは
    ログイン済みまたはログアウト済みの状態で開始され、
    `"unknown"` にはなりません）。ログインせずに
    アカウント選択画面を閉じると、
    `$event.error = "cancelled"` で
    `on_error` が実行されます。
*   **アカウント変更時のアトミックなリセット**:
    `account.id` が変更されるたびに、Aether は
    `session.*`、正規化エンティティ、リソースキャッシュ、
    ロールバックスタックを消去し、`storage.*` のキーを
    `account:<id>`（ログアウト時は
    `"default"`）に切り替え、コンパイル済みの
    レイアウトとトークンを維持したままアクティブな
    ルートを再読み込みします。

## クライアント `CredentialProvider` アダプターの登録

起動時に、カスタム SSO プロバイダまたは組み込みプロバイダ
（RFC 7636 `S256` PKCE 対応の
`OidcCredentialProvider`、または
`CookieCredentialProvider`）を登録します。

=== "Android"

<!-- snippet: host
object tokenStore {
  fun currentBearerCredential(): Credential? = null
  fun refreshBearerCredential(rejected: Credential): Credential? = null
}
-->

```kotlin
import com.google.aetherux.render.Auth
import com.google.aetherux.render.Credential
import com.google.aetherux.render.OidcCredentialProvider

Auth.provider = OidcCredentialProvider(
  issuer = "https://accounts.example.com",
  clientId = "android-client-id",
  redirectUri = "com.example.app:/oauth2redirect",
  tokenSupplier = { tokenStore.currentBearerCredential() },
  refreshSupplier = { rejected -> tokenStore.refreshBearerCredential(rejected) },
)
```

=== "iOS"

<!-- snippet: host
import Foundation
enum keyChainStore {
  static func currentToken() -> (token: String, expiresAt: Date?)? { nil }
  static func refreshToken(rejected: Credential) async -> (token: String, expiresAt: Date?)? { nil }
}
-->

```swift
import AetherUXSdk

Auth.shared.provider = OidcCredentialProvider(
  issuer: "https://accounts.example.com",
  clientId: "ios-client-id",
  redirectUri: "com.example.app:/oauth2redirect",
  initialAccount: AuthAccountInfo(id: "u_1", displayName: "Ada Lovelace", email: "ada@example.com"),
  tokenSupplier: { keyChainStore.currentToken() },
  tokenRefresher: { rejected in await keyChainStore.refreshToken(rejected: rejected) }
)
```

=== "Web"

<!-- snippet: host
declare const sessionTokenStore: {
  getAccessToken(): Promise<{token: string; expiresAt?: number} | null>;
  refreshAccessToken(): Promise<{token: string; expiresAt?: number} | null>;
};
---
-->

```ts
const {OidcCredentialProvider, registerCredentialProvider} = window.Aether;

registerCredentialProvider(
  new OidcCredentialProvider({
    issuer: 'https://accounts.example.com',
    clientId: 'web-client-id',
    redirectUri: `${location.origin}/oauth/callback`,
    getAccessToken: () => sessionTokenStore.getAccessToken(),
    refreshAccessToken: () => sessionTokenStore.refreshAccessToken(),
  }),
);
```

## サーバーでセッションを検証する（`server.auth`）

`aether_app_config.json` でリクエスト検証と
ルート保護を宣言的に設定します（シークレットは
リテラルではなく、必ず `{"env": "NAME"}` または
`{"file": "path"}` で参照してください）。

```json
{
  "server": {
    "auth": {
      "verifier": {
        "type": "session_endpoint",
        "url": "https://api.example.com/aether/session"
      },
      "principal": { "id": "user.id", "display_name": "user.name", "email": "user.email" },
      "protected_routes": ["/account/**", "/library"],
      "public_routes": ["/", "/legal/**"],
      "require": "none",
      "cache": { "ttl_secs": 30 }
    }
  }
}
```

*   **検証タイプ**: `session_endpoint`
    （`Cookie` と `Authorization` を転送し、
    `200` 応答を `cache.ttl_secs` の間
    キャッシュします）、`trusted_header`（IAP、
    Cloudflare Access、または oauth2-proxy
    配下で ID ヘッダーを読み取ります。`proxy_secret`
    が必要です）、および `static`（ローカル開発専用の
    `auth.dev.json`。本番環境では拒否されます）が
    あります。
*   **ルートの優先順位とキャッシュ**: `errors.*` と
    `login_route`
    （`sandbox.trusted_routes` に含める必要が
    あります）は常に公開され、次に
    `public_routes`、
    `protected_routes`、`require`
    （`"none"` または `"all"`）の順で評価されます。
    ログイン済みの SSR レスポンスには
    `Cache-Control: private`、
    `Vary: Authorization, Cookie`、および
    ユーザーごとの ETag が付与され、
    `sys.auth.account` には
    `{ id, displayName, email, avatarUrl }`
    のみが投影されます。

## 次のステップ

*   [プッシュ通知](notifications)で、アカウント
    切り替え時にプッシュトークンを再バインドします。
*   [サーバーを設定する](server)で、バックエンド
    エンドポイントと TLS を設定します。
