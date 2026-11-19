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
layout: "default"
---

Aether は、**認証情報**（ホストアプリのプラットフォーム認証情報プロバイダ内に保持され、ステート、CEL、スクリプト、ログ、`$event`
には一切入らない機密情報）と、レイアウトが `useAuth()` や `rememberAuth()`
で読み取る**アカウント表示ステート**（`sys.auth.{status, account, accounts}`）を明確に分離しています。

## 認証の設定（`aether_app_config.json`）

`aether_app_config.json`
で、アプリ全体のデフォルト認証情報モード（`"cookie"`、`"bearer"`、`"session"`）、認証情報の送信を許可する追加オリジン、およびエンドポイント単位のオーバーライドを設定します。

```json
{
  "auth": {
    "mode": "bearer",
    "origins": [
      "https://api.example.com"
    ],
    "login_route": "/signin"
  },
  "endpoints": {
    "/api/profile": {
      "auth": "bearer"
    },
    "/api/public/*": {
      "auth": "none"
    }
  },
  "errors": {
    "default": "/error"
  }
}
```

`login_route` は省略可能です。規約によりサインイン画面は
`/login`（`src/login.kt`、`src/login.swift`、`src/login.tsx`、または
`src/login.dart`）になります。

### 認証情報の付与ルール（`STATE_SEMANTICS.md` §22）

1.  **信頼されたルートと許可されたオリジンのみ:** アクティブなルートが信頼されており、リクエストの有効な `EndpointAuth` が
    `"none"` ではなく、かつ送信先 URL のオリジンがアプリのオリジンまたは `auth.origins`
    のエントリと一致する場合にのみ、Aether は認証情報を付与します。
2.  **信頼されていないルートとサードパーティの分離:** 外部オリジン、信頼されていないルート、画像・動画アセットの取得、およびスクリプト内の
    `http.fetch` 呼び出しには、認証情報は一切送信されません。
3.  **401 応答時の単一フライト トークン更新:** 認証付きリクエストが HTTP `401`（または gRPC
    `UNAUTHENTICATED`）を受け取ると、クライアントは `CredentialProvider.refresh` を 1
    回だけ呼び出し（同時発生した複数の 401 で合流）、リクエストを 1
    回再試行します。更新または再試行に失敗した場合、`sys.auth.status = "signed_out"`
    を設定し、`$event.error = "unauthenticated"` でアクションの `on_error` を実行します。ルート遷移の場合は
    `errors.401`（未設定ならログイン ルート `/login`、それもなければ `errors.default`）を描画します。

## レイアウトでの認証ステートの読み取りと認証アクションの実行

レイアウトからは、Compose の `rememberAuth()`、SwiftUI の `@Environment(\.aetherAuth)`、JSX の
`useAuth()`、または Flutter の `useAuth()` を使って `sys.auth.*`
を読み取り、`COMMAND_TYPE_AUTH`
操作（`sign_in`、`sign_out`、`switch_account`、`refresh`）を発行します。

\=== "Compose"

```kotlin
package app.screens

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp

@Composable
fun AccountBanner() {
  var authError by remember { mutableStateOf("") }
  val (status, account, accounts) = rememberAuth()

  Column(modifier = Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
    if (status == "signed_in") {
      Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text(text = account.displayName)
        Text(text = account.email)
        Button(onClick = { Aether.auth.signOut() }) { Text("Sign out") }
      }
    } else {
      Button(
        onClick = {
          Aether.auth.signIn(
            loginHint = "user@example.com",
            onSuccess = { authError = "" },
            onError = { err -> authError = err.error }
          )
        }
      ) {
        Text("Sign in")
      }
    }
  }
}
```

\=== "SwiftUI"

```swift
import SwiftUI

@Screen(title: "Account")
struct AccountBanner: View {
  @State private var authError = ""
  @Environment(\.aetherAuth) private var auth

  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      if auth.status == "signed_in" {
        HStack(spacing: 12) {
          AsyncImage(url: URL(string: auth.account.avatarUrl))
            .accessibilityLabel(auth.account.displayName)
            .frame(width: 40, height: 40)
            .cornerRadius(20)
          VStack(alignment: .leading, spacing: 2) {
            Text(auth.account.displayName)
              .fontWeight(.semibold)
            Text(auth.account.email)
          }
          Button("Sign out") {
            auth.signOut()
          }
        }
      } else {
        Button("Sign in") {
          auth.signIn(["hint": "user@example.com"])
        }
      }
      if !authError.isEmpty {
        Text(authError)
          .foregroundStyle(Color(red: 217 / 255, green: 48 / 255, blue: 37 / 255))
      }
    }
    .padding(16)
  }
}
```

\=== "JSX"

```tsx
export default function AccountBanner() {
  const { status, account, accounts, signIn, signOut, switchAccount } = useAuth();
  const [authError, setAuthError] = useState("");

  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 12, padding: 16 }}>
      {status === "signed_in" ? (
        <div style={{ display: "flex", gap: 12, alignItems: "center" }}>
          <img src={account.avatarUrl} alt={account.displayName} style={{ width: 40, height: 40, borderRadius: 20 }} />
          <div>
            <p style={{ fontWeight: 600, margin: 0 }}>{account.displayName}</p>
            <p style={{ margin: 0 }}>{account.email}</p>
          </div>
          <button onClick={() => switchAccount(accounts[0].id)}>Switch</button>
          <button onClick={() => signOut()}>Sign out</button>
        </div>
      ) : (
        <button
          onClick={() =>
            signIn({ hint: "user@example.com" })
              .then(() => setAuthError(""))
              .catch((err) => setAuthError(err.error))
          }
        >
          Sign in
        </button>
      )}
      {authError !== "" && <p style={{ color: "#d93025" }}>{authError}</p>}
    </div>
  );
}
```

\=== "Flutter"

```dart
import 'package:flutter/material.dart';

class AccountBanner extends StatefulWidget {
  const AccountBanner({super.key});

  @override
  State<AccountBanner> createState() => _AccountBannerState();
}

class _AccountBannerState extends State<AccountBanner> {
  String authError = '';

  @override
  Widget build(BuildContext context) {
    final auth = useAuth();
    return Padding(
      padding: const EdgeInsets.all(16),
      child: Column(
        spacing: 12,
        children: [
          if (auth.status == 'signed_in')
            Row(
              spacing: 12,
              children: [
                Text(auth.account.displayName),
                Text(auth.account.email),
                ElevatedButton(
                  onPressed: () => auth.signOut(),
                  child: const Text('Sign out'),
                ),
              ],
            )
          else
            ElevatedButton(
              onPressed: () => auth.signIn({'hint': 'user@example.com'}),
              child: const Text('Sign in'),
            ),
          if (authError.isNotEmpty)
            Text(authError, style: const TextStyle(color: Color(0xFFD93025))),
        ],
      ),
    );
  }
}
```

### 読み取り専用ステートキー

キー                  | 型        | 値
:------------------ | :------- | :---------------------------------------------
`sys.auth.status`   | `string` | `"signed_in"`、`"signed_out"`、または `"unknown"`
`sys.auth.account`  | `object` | アクティブな `{ id, displayName, email, avatarUrl }`
`sys.auth.accounts` | `array`  | `CredentialProvider` が認識しているアカウント一覧

レイアウト コマンド、スクリプト、またはサーバーのステート デルタから `sys.auth` や `sys.auth.*` へ直接書き込もうとすると、ステート
ストアによって拒否されます。

### アカウント変更時のリセット（`STATE_SEMANTICS.md` §22 ルール 4）

サインイン中の `account.id` が変化したとき（サインイン、サインアウト、アカウント切り替え）、Aether はアトミックに次の処理を実行します。

-   `session.*`、正規化エンティティ ストア、`resource.*` と宣言済みリソース データキー、楽観的ロールバック スタック、およびルート
    データ キャッシュを消去します。
-   コンパイル済みレイアウト、スタイル、デザイン トークン（ユーザーに依存しないもの）は保持します。
-   各アカウントの永続設定を分離するため、`storage.*` の名前空間を `account:<id>`（サインアウト時は
    `"default"`）へ切り替えます。
-   アクティブなルートを再リクエストし、`sys.auth` のステート変更通知を発火します。

### `"unknown"` は読み込み中を表す

プロバイダから最初の状態が報告されるまで（またプロバイダ未登録時も）、`sys.auth.status` は `"unknown"`
になります。これはサインアウト状態ではありません。セッションの消去や `storage.*`
の切り替えは行われず、以前と同じアカウントが報告された場合は何もリセットされません。読み込み中として扱い、ステータスが `"signed_out"`
になるまではプレースホルダを表示し、サインイン画面へのリダイレクトや「サインイン」ボタンの表示は控えてください。サーバーでレンダリングされたウェブページは最初からサインイン済みまたはサインアウト状態で始まり、`"unknown"`
になることはありません。

## クライアントの `CredentialProvider` アダプタ

アプリは起動時に `CredentialProvider` を登録します。Google アカウントや社内 SSO SDK などのカスタム
プロバイダのほか、組み込みプロバイダ（RFC 7636 `S256` PKCE 対応の `OidcCredentialProvider`、または
`CookieCredentialProvider`）を利用できます。

### Android

<!-- snippet: host
object tokenStore {
  fun currentBearerCredential(): Credential? = null
  fun refreshBearerCredential(rejected: Credential): Credential? = null
}
-->

```kotlin
import com.google.aetherux.render.Auth
import com.google.aetherux.render.AuthAccountInfo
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

### iOS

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

### Web

ウェブ ランタイムはプロバイダ API を `window.Aether` に公開します。トークン コールバックは
`{token, expiresAt?}`（存在しない場合は `null`）を返します。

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

`signIn` や `switchAccount`
がサインイン完了に至らず終了した場合（ユーザーがアカウント選択ダイアログを閉じた場合など）、ステートは変更されず、すべてのプラットフォームで
`$event.error = "cancelled"` を伴う `on_error` が実行されます。

## サーバー側での認証検証（`server.auth`）

サーバーは各リクエストの認証情報を検証し、どのルートにサインインが必要かを判定します。どちらも `aether_app_config.json`
だけで設定でき、サーバー コードを書く必要はありません。シークレットはファイル内に直接書かず、参照（`{"env": "NAME"}` または
`{"file": "path"}`）として指定します。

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
      "cache": { "ttl_secs": 30 },
      "on_verifier_error": "unavailable"
    }
  }
}
```

### ベリファイアの種類

-   **`session_endpoint`**（推奨）: サーバーはリクエストの `Cookie` および `Authorization`
    ヘッダー（`forward_headers`）をバックエンドへ転送します。サインイン済みユーザーには `200` と JSON（`principal`
    でフィールドをマッピング）、未ログイン ユーザーには `{"signed_in": false}` を含む `200` または
    `204`、無効・期限切れセッションには `401`、停止アカウントには `403` を返します。SSO SDK やセッション
    ストアなどの独自ロジックは、任意の言語でこのエンドポイントの背後に実装できます。応答は認証情報のハッシュをキーとして `cache.ttl_secs`
    秒間キャッシュされます（エラーはキャッシュされません）。
-   **`trusted_header`**: ユーザー認証を行うリバース プロキシ（IAP、Cloudflare Access、oauth2-proxy
    など）の背後に配置する場合に使用します。ID
    ヘッダー名（`id_header`、`email_header`、`name_header`、`avatar_header`、任意の
    `strip_prefix`）と、プロキシが全リクエストに付与する共有シークレット（`"proxy_secret": {"header":
    "X-Aether-Proxy-Secret", "value": {"env":
    "PROXY_SECRET"}}`）を指定します。共有シークレットがないと任意のクライアントが ID
    ヘッダーを偽装できるため、サーバーは起動を拒否します。
-   **`static`**（開発専用）: 設定ファイルと同じディレクトリにある `auth.dev.json` に、各プリンシパルと `bearer`
    トークンまたは `cookie` を列挙します。本番サーバーでは拒否されます。

### ルートの保護判定

最初に一致したルールが適用されます。

1.  エラー画面（`errors.*`）、ログイン ルート、および組み込みルートは常に公開されます。
2.  `public_routes`（`*` は 1 セグメント、`**` は任意の深さに一致）。
3.  `protected_routes`。
4.  `require`: `"none"`（デフォルト）または `"all"`。

未ログインのまま保護されたルートへアクセスすると、要求された URL のままステータス `401`
でサインイン画面（`errors.401`、未設定ならログイン ルート、それもなければ
`errors.default`）が描画されます。サインインが完了すると、そのルートがサインイン済み状態で再読み込みされます。公開ルートでは、期限切れ
Cookie やベリファイア障害があってもエラーにはせず未ログイン状態でページを描画します。

ベリファイアが応答しない場合、保護されたルートは `503` を返します（`"on_verifier_error": "unauthenticated"`
を設定するとサインイン画面を表示します）。無効な `server.auth` 設定がある場合、サーバーは起動時に停止します。

### ログイン ルート

すべてのアプリは規約により **`/login`**（`src/login.kt`、`src/login.swift`、`src/login.tsx`、または
`src/login.dart`）をサインイン画面として持ち、ブランク テンプレートから作成した新規アプリにも最初から含まれています。別のルートを使うには
`"auth": {"login_route": "/signin"}` を設定します。ログイン ルートは常に公開されますが、サインイン
コマンドは信頼されたルートでのみ実行されるため、`sandbox.trusted_routes` に含める必要があります。

### サーバーが送信する内容

サインイン済みユーザー向けにレンダリングされたページには初回描画用の `sys.auth.*` ステートが含まれ、共有キャッシュに保存されないよう
`Cache-Control: private`、`Vary: Authorization, Cookie`、およびユーザーごとにソルトされた ETag
が付与されます。`sys.auth.*` に投影されるのは `Principal`
の表示用フィールド（`id`、`displayName`、`email`、`avatarUrl`）のみで、ベリファイア応答のその他のフィールドや生の認証情報が
HTML、`__AE_STATE__`、protobuf レスポンスにシリアライズされることは一切ありません。
