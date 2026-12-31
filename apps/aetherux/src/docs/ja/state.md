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
title: "状態、ストレージ、フォーム"
sidebar_title: "状態、ストレージ、フォーム"
description: "5 つの状態スコープ（props、state、session、storage、sys）、ダイアレクト間の状態・エンティティフック、楽観的ロールバック、サーバーの state_delta パッチ。"
layout: "default"
---

Aether は Common Expression Language（CEL）の AST と宣言的な
状態コマンドを使用して、リアクティブなバインディングを Rust で
ローカルに評価します。標準的な状態、派生式、楽観的なエンティティ
更新に JavaScript VM は不要です。

## 5 つの状態スコープ

| スコープ | ライフタイムとバッキングストア | アクセスと信頼ルール |
| :--- | :--- | :--- |
| **`props`** | 読み取り専用の親コンポーネントのプロパティ、またはリクエスト時のサーバーデータ（`props.user`）。 | コンポーネントツリー全体で利用可能。 |
| **`state`** | 変更可能な画面ローカルの状態（`state.<key>`）。ルートのアンマウント時にリセットされます。 | 信頼されていないルートは `sandbox.*` キーに制限されます。 |
| **`session`** | ルート遷移をまたいで保持されるインメモリのプロセス状態（`session.<key>`、ウェブでは `sessionStorage`）。 | 信頼されたルートのみ。 |
| **`storage`** | デバイス上の永続ストレージ（`storage.<key>`、モバイルでは SQLite、ウェブでは `localStorage`）。 | 信頼されたルートのみ。 |
| **`sys`** | 読み取り専用のデバイスおよびビューポートのシグナル（`sys.theme`、`sys.screenWidth`、`sys.locale`）。 | すべてのルートで読み取り可能。 |

ルートファイルの隣に `<route>.mock.json` サイドカーファイルを
配置するか、静的な `.json` ファイルをインポートすると、
オフライン用やプレビュー用の初期データを投入できます
（`import data from "./d.json"` はコンパイル時に `state.data` を
初期化し、JSON の欠落や形式不正は `AE1063` で失敗します）。

## ダイアレクト間の状態・リソースプリミティブ

| 用途 | Compose (`.kt`) | SwiftUI (`.swift`) | JSX (`.tsx`) | Flutter (`.dart`) |
| :--- | :--- | :--- | :--- | :--- |
| **画面状態** | `remember { mutableStateOf(...) }` | `@State` | `useState(init)` | `State<T>` フィールド + `setState` |
| **セッション状態** | `rememberSessionState(key, init)` | `@SceneStorage(key)` | `useSession(init)` / `useSession(key, init)` | `@SessionState` |
| **永続ストレージ** | `rememberStorageState(key, init)` | `@AppStorage(key)` | `useStorage(init)` / `useStorage(key, init)` | `@PersistentState` |
| **キャッシュ付き HTTP クエリ** | `rememberQuery(id, url)` | `@AetherQuery(id, url:)` | `useQuery(id, url, opts?)` | `@QueryResource` |
| **正規化エンティティ** | `rememberEntity(type, id)` | `@AetherEntity(type, id:)` | `useEntity(type, id)` | `@EntityResource` |
| **エンティティコレクション** | `rememberEntitySet(id, opts)` | `@AetherEntitySet(id, ...)` | `useEntitySet(id, opts)` | `@EntitySetResource` |
| **フォームとコンテキスト** | `serverAction(...)`、レキシカル引数 | `Aether.dispatchAction(...)` | `useActionState`, `useOptimistic`, `useContext` | `http.post` + `setState` |

状態宣言に関するコンパイラの制約は次のとおりです。

*   **リテラル初期化子（`AE1059`、`AE1069`）**: 状態の初期値はコンパイル時
    リテラルである必要があります（`AE1059`）。コードエディタの `useState('{"kind": "plan2d"}')` のように JSON
    に見える文字列は、 すべてのクライアントで文字列として始まります。コレクションを意図する
    場合は、実際の配列リテラルやオブジェクトリテラル（`useState([1, 2])`）を 渡してください。`AE1069` が JSON
    テキストを拒否するのは、クライアントが 型のないテキストから値を読み戻す場合だけです（`useStorage` の初期値、
    実験のデフォルト値、条件付きで描画されるコンポーネントの状態）。
*   **リピーター行内でのローカル状態は不可（`AE1090`）**:
    `.map(...)` や `renderItem` の内部で描画されるコンポーネントは、
    1 つの共有リピーターテンプレート（`Each`）にインライン展開
    されます。繰り返される子コンポーネント内で `useState` を宣言
    すると、すべての行で 1 つの状態スロットが共有されてしまいます
    （`AE1090`）。アイテム単位の状態は、リストレコード上、アイテム
    ID をキーとするマップ内、または `useEntity` 経由で保持して
    ください。
*   **カスタムフックとコンポーネントの状態スコープ（`AE1111`、`AE1112`）**:
    Aether はカスタムフック（`use*`）と子コンポーネントをコンパイル時に静的に
    インライン展開します。カスタムフックや子コンポーネント内の `useState` は
    呼び出し箇所ごとにスコープされるため（`<Name>_N__<var>`）、リテラルキーの
    `Aether.read("var")` / `Aether.write("var", ...)` ではなくフックが返す値と
    セッターを使用してください（`AE1112`）。一方、`useStorage` と `useSession`
    はインスタンス接頭辞なしで常にグローバル（`storage.<key>`、`session.<key>`）
    に保持され、明示的なフラットキー（`useStorage("density", "cozy")`、`AE1111`
    で検証）も指定できます。カスタムフック内の JS ハンドラは呼び出し箇所ごとに
    複製されず、フックインスタンスごとに 1 度だけスクリプトモジュールへ巻き上げられます。
*   **トップレベル文（`AE1113`、`AE1114`）**:
    ルートやインポートしたモジュールの先頭にある文
    （`Object.assign(registry, {...})`、`init()`、ループなど）は、画面の
    スクリプト読み込み時に JavaScript のモジュール評価順で 1 度だけ実行され
    ます。例外はコンソールに報告され、画面は動作を続けます。実行時に値を持た
    ないもの（JSX、コンポーネント、パッケージのインポート、`import.meta`、
    トップレベルの `await`）が必要な文は `AE1113` を出して除外されます。
    `AE1114` は、ほかで使われていない同名のインポートをフックの束縛が隠して
    いる場合に警告します。
*   **型付きバインディング（`AE1042`–`AE1044`、`AE1058`）**:
    複数選択の選択肢リストは、スカラー文字列ではなく配列の状態に
    バインドする必要があります（`AE1042`、`AE1043`）。未サポートの
    バインディング式やリストフィルタは `AE1058` または `AE1044` を
    出力します。

## 正規化エンティティと楽観的ロールバック

`useQuery` と `useEntitySet` には明示的な `fetchUrl` が必要であり
（`AE1083`）、`useEntitySet` には `:` を含まない `entityType`
文字列が必要です（`AE1082`）。すべてのルートはリソース `id` ごとに
アプリ全体で単一のキャッシュエントリを共有するため、2 つのルートが
同じ `id` を異なるキャッシュ設定やフェッチ設定で宣言するとビルドが
失敗します（`AE1089`）。

失敗した更新を自動的にロールバックするには、`updateEntity`（または
`removeEntity`）の `rollbackId` と、`Aether.serverAction`
（Compose では `serverAction`、SwiftUI では
`Aether.dispatchAction`）の `rollbackOnError: true` を
組み合わせます。

```tsx
export default function PostCard({ postId }: { postId: string }) {
  const [post, updatePost] = useEntity("post", postId);

  const handleLike = () => {
    updatePost(
      (prev) => ({ likes: (prev?.likes || 0) + 1 }),
      { rollbackId: "rb_like" }
    );
    Aether.serverAction(
      "/api/posts/like",
      { id: postId },
      { rollbackOnError: true, rollbackId: "rb_like" }
    );
  };

  return <Button onClick={handleLike}>Likes: {post?.likes || 0}</Button>;
}
```

楽観的編集の進行中にバックグラウンドでの再フェッチやサーバーデルタが
到着した場合、Aether は保留中の楽観的な値の下に最新のサーバー
フィールドをリベースするため、その後にロールバックが発生しても最新の
サーバースナップショットが復元されます。

## 増分 `state_delta` レスポンス

アクションエンドポイント（`POST` JSON または gRPC の
`SubmitAction`）は、レイアウトツリーを再送することなく状態や正規化
エンティティをインプレースでパッチ更新でき、スクロール位置、入力
フォーカス、実行中のアニメーションをそのまま維持します。

```json
{
  "state_delta": [
    { "op": "replace", "path": "/likes", "value": 43 },
    { "op": "add", "path": "/comments", "value": { "id": "c1", "text": "Nice!" } }
  ],
  "result": { "status": "ok" },
  "entities": {
    "comment:c1": { "id": "c1", "text": "Nice!" }
  }
}
```

| パッチ `op` | 対象 | クライアントの動作 |
| :--- | :--- | :--- |
| **`replace`** | スカラー、マップ、またはリストのキー | キーを更新し、依存するバインディングのみを再評価します。 |
| **`add`** | リストのキー | 要素を末尾に追加し（未設定の場合はリストを作成）、新しいリピーター行のみをマウントします。 |
| **`remove`**（`value` あり） | リストのキー | 残りの行インスタンスを維持したまま、`value` とディープイコールな要素を削除します。 |
| **`remove`**（`value` なし） | 任意の状態キー | 状態ストアからキーを削除します。 |

## 組み込みの `sys` 環境キー

| キー | 型 | 説明 |
| :--- | :--- | :--- |
| `sys.platform` | `"android" \| "ios" \| "web" \| "flutter"` | ホストプラットフォームの識別子。 |
| `sys.screenWidth`, `sys.screenHeight` | `number` | 密度非依存ピクセル（`dp` または CSS `px`）単位のビューポートサイズ。 |
| `sys.theme` | `"light" \| "dark"` | 有効なシステムまたはアプリのカラースキーム。 |
| `sys.contrast` | `"normal" \| "more"` | 有効なハイコントラストのユーザー補助設定。 |
| `sys.locale`, `sys.deviceLocale` | `string` | ネゴシエートされたアプリロケール（メッセージ用）と、デバイスの地域ロケール（数値・日付フォーマット用）。 |
| `sys.dir` | `"ltr" \| "rtl"` | 有効なレイアウト方向。 |
| `sys.network` | `"wifi" \| "cellular" \| "offline"` | デバイスの接続状態（キューに入ったオフライン編集は `sys.offline.pending` と `sys.offline.rejected` で追跡されます）。 |
| `sys.experiments` | `Record<string, unknown>` | 有効な実験フラグとバリアントの割り当て。詳しくは、[実験を実行する](experimentation)をご覧ください。 |

## 次のステップ

*   [ルート、キャッシュ、プリフェッチ](navigation)で、ルート遷移、
    SWR キャッシュ、オフラインキューを設定する。
*   [AI 生成 UI を埋め込む](quickstart)で、ネイティブホストアプリと
    `AetherHost` の間で状態を共有する。
*   [サーバーを設定する](server)で、バックエンドでのサーバー
    アクションを処理する。
