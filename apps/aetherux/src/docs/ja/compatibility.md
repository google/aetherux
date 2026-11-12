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
title: "React と Compose の互換性"
layout: "default"
---

Aether は、標準のコンポーネントと状態に対してクライアントサイドの JavaScript エンジンを必要とせずに、宣言型 UI
のソースコードをマルチプラットフォームのレイアウトにコンパイルします。コンパイラ
プロファイルを設定して診断の厳密さを適用したり、スクリプティングを無効にして軽量なアプリケーションを生成したり、Aether の中間表現に直接変換される標準的な
Compose、SwiftUI、HTML/React、Flutter/Dart のイディオムを使用したりできます。

スタイルシートとデザイントークンの作成については、[デザイントークンとテーマ設定](theming)をご覧ください。

## コンパイラ プロファイル

Aether は、迅速なローカル プロトタイピングと本番 CI パイプラインでの厳密な検証のバランスを取るために、3 つのコンパイラ プロファイルを提供しています。

`aether_app_config.json` の `compiler` キー配下でコンパイラ プロファイルを設定するか、`bin/aether build` に `--profile` フラグを渡します。

```json
{
  "name": "MyAetherApp",
  "version": "1.0.0",
  "compiler": {
    "profile": "parity"
  }
}
```

次の表に、各コンパイラ プロファイルを示します。

| プロファイル | 動作 | 推奨されるユースケース |
| :--- | :--- | :--- |
| **`permissive`** | 致命的なエラー（`FATAL`）が発生した場合にのみコンパイルを停止します。標準の診断エラー（`AE2101` や `AE2102` など）および警告ではビルドは停止しません。 | 迅速なプロトタイピング、探索的なリファクタリング、ローカル実験。 |
| **`parity`** *（デフォルト）* | 致命的なエラーまたは標準のコンパイル エラーが発生した場合（`total_errors > 0`）にコンパイルを停止します。警告ではビルドは停止しません。 | 標準的なローカル開発および機能テスト。 |
| **`strict`** | エラーまたは警告が発生した場合（`total_errors > 0 || total_warnings > 0`）にコンパイルを停止します。 | 本番リリースビルドおよび CI の品質ゲート。 |

## スクリプティングと軽量アプリ

デフォルトでは、Aether はクライアント スクリプティングを有効にし、モバイル プラットフォームに Boa JavaScript エンジンを組み込んで命令型のクロージャやコンパニオン スクリプトを実行します。アプリケーションが宣言型 UI と組み込みの状態アクションのみを使用する場合は、スクリプティングを無効にして軽量なクライアント バンドルを生成できます。

`aether_app_config.json` で `scripting` 設定を構成します。

```json
{
  "name": "MyAetherApp",
  "version": "1.0.0",
  "compiler": {
    "profile": "parity"
  },
  "scripting": "disabled"
}
```

コマンドラインからスクリプティングの設定を上書きすることもできます。

```bash
bin/aether build --scripting disabled
```

Android では、`bin/aether build --platform=android` によって Boa エンジンを省いた軽量コアライブラリがビルドおよびステージングされます。

### アクションのプルーニング

スクリプティングを無効にすると、コンパイラはすべてのイベント ハンドラとジェスチャーを解析します。

* **宣言型アクション**: 宣言型 AST コマンド（`SetState`、`ToggleState`、`Navigate`、`Back`、`OpenUrl`、`Parallel` など）に変換されるハンドラは、Android、iOS、ウェブで引き続きネイティブに実行されます。
* **非宣言型アクション**: 宣言型 AST コマンドに変換できない命令型の JavaScript クロージャを含むハンドラは、コンパイルされた `node.actions` マップから除外（プルーニング）されます。プルーニングにより、機能しないノードにモバイルのタッチリスナー、ジェスチャー レコグナイザ、リップル アニメーションがアタッチされるのを防ぎます。

コンパイラがアクションをプルーニングすると、診断 `AE2101`（`Severity: Error`）が出力されます。

### スクリプト モジュールの省略

スクリプティングが無効な場合、コンパイラはクライアント バンドルからコンパイル済みの `script_module` バイトコードとソース文字列を省略し、バンドル サイズとメモリ使用量を削減します。

コンパイラがスクリプト モジュールを省略すると、診断 `AE2102`（`Severity: Error`）が出力されます。

### クライアント フットプリントの削減

アプリケーション全体でスクリプティングを無効にすると、次の 2 つの方法でクライアント バイナリのサイズが削減されます。

1. **コンパイル時の除外**: コンパイル中にスクリプトの実行が無効化され、スクリプト エンジンのオーバーヘッドがない軽量ビルドが生成されます。
2. **軽量ネイティブ ターゲット**: モバイル ハーネスは Android および iOS で軽量コア ライブラリにリンクされ、パッケージ サイズを数メガバイト節約します。

## 軽量アプリ向けのコンパイラ診断

次の表に、スクリプティングを無効にしてビルドした際に出力される診断を示します。

| コード | 重大度 | 説明 | 解決方法 |
| :--- | :--- | :--- | :--- |
| **`AE2101`** | `Error` | ハンドラを宣言型 AST コマンドに変換できず、スクリプティングが無効になっているため、アクションが省略されました。 | 宣言型アクション（`onTap={() => setCount(c => c + 1)}` や `onClick={() => Aether.navigate("/home")}` など）を使用してイベント ハンドラを書き換えるか、`aether_app_config.json` で `"scripting": "enabled"` を設定します。 |
| **`AE2102`** | `Error` | スクリプティングが無効になっているため、画面のスクリプト モジュールからヘルパー関数が省略されました。 | ヘルパーを宣言型のコマンドと式に置き換えるか、`aether_app_config.json` で `"scripting": "enabled"` を設定します。 |

`permissive` モードでは、`AE2101` または `AE2102` エラーが発生してもコンパイルは成功します。`parity` および `strict` プロファイルでは、意図しない機能の欠落を防ぐためにこれらのエラーでコンパイルが停止します。

ルートの信頼設定は、スクリプト モジュールが出力されるかどうかには影響しません。スクリプティングが有効な場合、`sandbox.trusted_routes` 外の信頼されていないルートも、信頼済みルートと同じスクリプト モジュールを配信します。クライアント ランタイムがそのスクリプトの実行場所を決定します（信頼済みルートではホスト権限で実行し、信頼されていないルートではモバイルの Boa やウェブの `null` オリジン iframe などのサンドボックス内で実行します）。また、信頼されていないルートでは、コンパイラによってイベント トリガーあたり最大 8 コマンドの制限（`AE1040`）が適用されます。

## HTML 要素のエイリアス

JSX で標準の HTML 要素を記述すると、コンパイラはウェブ SSR とユーザー補助のためにセマンティックな HTML タグを保持したまま、マルチプラットフォーム プリミティブに変換します。

| HTML 要素 | コンパイラの動作 | 推奨されるアプローチ |
| :--- | :--- | :--- |
| `<div>`, `<section>`, `<main>`, `<article>`, `<header>`, `<footer>`, `<nav>`, `<aside>`, `<form>` | `<Box>` に変換されます（`<form>` に `role="form"` を設定し、子の `<button type="submit">` に送信アクションを伝播します）。 | `<Box>`、`<Stack>`、またはセマンティックな HTML コンテナを直接使用します。 |
| `<span>`, `<label>`, `<p>` | インラインの `<span>` とブロックの `<p>` のセマンティクスを保持したまま `<Text>` に変換されます。 | `<Text>`、`<span>`、または `<p>` を直接使用します。 |
| `<h1>` 〜 `<h6>` | `a11yHeadingLevel` が `1` 〜 `6` に設定された `<Text>` に変換されます。 | `<h1>`〜`<h6>` または `<Text a11yHeadingLevel={1}>` を使用します。 |
| `<button>`, `<input type="button">`, `<input type="submit">` | `<Button>` に変換されます（`type="submit"` の場合は囲んでいる `<form onSubmit>` アクションを継承します）。 | `<Button>` または `<button>` を直接使用します。 |
| `<a href="...">`, `<Link href="...">`, `<Link to="...">` | 内部ルート用の `Navigate` または外部 URL 用の `OpenUrl` を持つインタラクティブなリンクノードに変換されます。 | `<Link href="...">` または `<a href="...">` を使用します。 |
| `<img>`, `<input type="image">` | `<Image>` に変換されます（`src`、`srcSet`、`alt`、`loading`、`decoding`、`fetchPriority`、`crossOrigin`、`referrerPolicy` を保持します）。 | `<Image src="..." />` または `<img>` を使用します。[画像、動画、オーディオ](media)をご覧ください。 |
| `<video>` | `<Video>` に変換されます（`src`、`poster`、`controls`、`autoPlay`、`loop`、`muted`、`playsInline`、`preload`、`crossOrigin` を保持します）。 | `<Video src="..." />` または `<video>` を使用します。[画像、動画、オーディオ](media)をご覧ください。 |
| `<audio>` | `<Audio>` に変換されます（`src`、`controls`、`autoPlay`、`loop`、`muted`、`preload`、`crossOrigin` を保持します）。 | `<Audio src="..." />` または `<audio>` を使用します。[画像、動画、オーディオ](media)をご覧ください。 |
| `<iframe>` | サンドボックス化された WebView である `<HTML>` に変換されます（`srcDoc` または `src`、`params`、`sandbox`、`title` を保持します）。 | `<HTML sourceHTML="..." />` または `<iframe>` を使用します。[サンドボックス HTML と WebView](webviews)をご覧ください。 |
| `<canvas>` | `onDraw` / `draw` が指定されている場合は 2D `<Canvas>` サーフェスに、それ以外の場合はネイティブ キャンバス ビューポートに変換されます。 | `<svg>` または `<canvas onDraw={...} />` を使用します。[SVG と Canvas グラフィックス](graphics)をご覧ください。 |
| `<input>`, `<input type="text">`, `<textarea>` | `<Input>` / `<TextArea>` に変換されます。 | `<Input>` または `<input>` を直接使用します。 |
| `<input type="checkbox">` | `<Checkbox>` に変換されます。 | `<Checkbox>` または `<input type="checkbox">` を使用します。 |
| `<input type="radio">` | `<RadioButton>` に変換されます。 | `<RadioButton>` または `<input type="radio">` を使用します。 |
| `<select>` | `<Picker>` に変換されます。 | `<Picker>` または `<select>` を使用します。 |
| `<input type="date">` | `<DatePicker>` に変換されます。 | `<DatePicker>` または `<input type="date">` を使用します。 |
| `<table>`, `<thead>`, `<tbody>`, `<tfoot>`, `<tr>`, `<th>`, `<td>`, `<caption>`, `<colgroup>`, `<col>` | `a11yRole`（`row`、`columnheader`、`rowheader`、`cell`、`caption`）と `colSpan` / `rowSpan` メタデータを持つ構造化されたテーブル コンテナおよびセルに変換されます。 | `<Table>`、`<TableRow>`、`<TableHeader>`、`<TableCell>`、または標準の HTML `<table>` 要素を使用します。 |

## HTML およびウェブ属性のエイリアス

コンパイラは、一般的なウェブ属性と ARIA プロパティをマルチプラットフォームのノード プロパティに正規化します。

| ウェブ属性 | コンパイラの動作 | 推奨されるアプローチ |
| :--- | :--- | :--- |
| `onClick={...}` | メインのタップ/クリック トリガー（`onPress` / `onTap`）に変換されます。 | `onClick={...}`、`onPress={...}`、または `onTap={...}` を使用します。 |
| `class="..."` | `className` に正規化されます。 | `className="..."` を使用します。 |
| `colSpan={...}` / `colspan="..."` | セルの列スパンを設定します（Kotlin では `Modifier.colSpan(n)`）。 | `colSpan` または `Modifier.colSpan(n)` を使用します。 |
| `rowSpan={...}` / `rowspan="..."` | セルの行スパンを設定します（Kotlin では `Modifier.rowSpan(n)`）。 | `rowSpan` または `Modifier.rowSpan(n)` を使用します。 |
| `scope="col\|row"` | `scope` を設定し、`a11yRole="columnheader"` または `"rowheader"` を割り当てます。 | `scope="col"` または `Modifier.tableScope("col")` を使用します。 |
| `aria-label="..."`, `alt="..."` | `a11yLabel` に変換されます。 | `a11yLabel="..."` または `alt="..."` を使用します。 |
| `role="..."` | `a11yRole` に変換されます。 | `a11yRole="..."` または `role="..."` を使用します。 |
| `aria-hidden={true}` | `a11yHidden` に変換されます。 | `a11yHidden={true}` を使用します。 |
| `aria-description="..."`, `aria-describedby="..."` | `a11yHint` に変換されます。 | `a11yHint="..."` を使用します。 |
| `aria-level="..."` | `a11yHeadingLevel` に変換されます。 | `a11yHeadingLevel={...}` を使用します。 |
| `style={{ flexDirection: "row" }}` | 水平スタック レイアウト（`direction="horizontal"`）に変換されます。 | `<Stack direction="horizontal">` または `<HStack>` を使用します。 |
| `style={{ cornerRadius: ... }}` | `borderRadius` に正規化されます。 | `borderRadius` を使用します。 |
| `lang="..."` / `lang={...}` | ノードの `language_tag`（リテラルの場合）または `lang` 状態バインディングを設定し、サブツリー内のフォーマッタ呼び出し（`formatNumber`、`formatDateTime`、`formatRelativeTime`、`formatList`、`Intl.*`）のデフォルト `locale` を設定します。 | フォーマッタ呼び出しでの明示的な `locale` オプションは継承された `lang` スコープを上書きします。`lang` スコープ内で実行時オプションを渡すと警告 `AE2504` が出力されます。 |

## サポートされているフック

JSX コンパイラは、標準の React フックおよび Aether フックをコンパイル時に変換します。

| フック | コンパイラの動作 | 推奨されるアプローチ |
| :--- | :--- | :--- |
| `useRouter` | `{ push, replace, back, prefetch }` を返します。 | `router.push()` または `Aether.navigate()` を使用します。 |
| `useNavigate` | `-1` による戻る操作をサポートする呼び出し可能な `navigate(to, { replace })` 関数を返します。 | `useNavigate()` または `Aether.navigate()` を使用します。 |
| `useEffect`, `useLayoutEffect` | `useEffect(fn, [])` は所有ノードの `onAppear` および `onDisappear` アクションに変換され（`AE1027`）、すべてのプラットフォームでマウント後に実行されます。返されたクリーンアップ関数は `onDisappear` ハンドラになります。空でない依存配列は `AE1002` を出力します。スクリプト モジュールに残るその他のフック呼び出しは `AE2107` を出力し、省略されます。 | 宣言型のライフサイクル トリガー（`onAppear`、`onDisappear`、`onChange`）または `useQuery` / `useEntitySet` を優先してください。 |
| `useMemo` | `useMemo(() => expr, deps)`（`const` 宣言を含むブロック本体を含む）をコンパイル時に展開し、リアクティブな CEL バインディングに変換します。 | 標準の式または `useMemo` を使用します。 |
| `useCallback` | イベント ハンドラ（`onClick={handleSave}`）が宣言型 AST コマンドに直接変換されるように、コンパイル時に `useCallback(fn, deps)` を展開します。 | コールバック関数または `useCallback` ハンドラを直接渡します。 |
| `useRef` | 要素の識別キー（`id`）にマッピングされます。 | コンポーネントの `id` プロパティまたは状態変数を使用します。 |
| `useId` | コンパイル時に決定論的な文字列 ID を生成します。 | セマンティックな文字列 ID（`id="pricing"` など）または `useId()` を使用します。 |

## サポートされているコンポーネントと制御フローのパターン

コンパイラは、React コンポーネントの宣言、制御フローのガード、およびプロパティ転送パターンをコンパイル時に変換します。

| パターン                       | コンパイラの動作                                                        | 備考                                               |
| :------------------------- | :-------------------------------------------------------------- | :----------------------------------------------- |
| `function Comp(props) {}`  | モジュールやファイルの境界を越えて（`export const`、`export default`）、またはレキシカル     | デフォルトのパラメータ値、ネストされた分割代入、および JSX 子要素位置でのレンダー      |
: および `const Comp = (props)  : スコープのキャプチャとインスタンスごとの状態を持つ別のコンポーネント本体内にネストして、呼び出し箇所にインライン展開されます。 : ヘルパー呼び出し（`{renderChip(x)}`）をサポートします。変更可能な `let`  :
: => ...`                    :                                                                 : / `var` コンポーネント バインディングは `AE1047` を出力します。        :
| `React.memo(Comp)` および     | コンパイル時に透過的に展開されます。                                              | `forwardRef` の第 2 パラメータ `ref` は呼び出し元の            |
: `forwardRef((props, ref)   :                                                                 : `ref={...}` 属性をバインドします。                          :
: => ...)`                   :                                                                 :                                                  :
| 早期リターンの `if` / `else`      | 返される各ブランチに相互排他的な `render_condition` ガードを合成します。                  | 静的に判明している真偽値またはリテラル条件は、コンパイル時に不要なブランチをプルーニングします。 |
: ガード（`if (loading) return   :                                                                 :                                                  :
: <Spinner />;`）             :                                                                 :                                                  :
| `switch (disc) { case ...: | 値を返す各ケースに対して等価ガードとフォールバック ガードを合成します。                            | 共有の `return` への複数ケースのフォールスルーをサポートします。            |
: return <View />; }`        :                                                                 :                                                  :
| 残余プロパティの分割代入（`const { a,   | 静的に判明しているプロパティ マップや転送されたプロパティ マップを、カスタム コンポーネントとネイティブ           | `{...rest}`                                      |
: ...rest } = props`）および JSX : ホスト要素の両方に展開します。                                                 : の後に記述された明示的な属性はそれ以前のスプレッドキーを上書きし、`style`         :
: スプレッド（`<Box {...rest} />`） :                                                                 : オブジェクトはソースコードの順序でマージされます。                        :
| プロパティとして渡されるコンポーネント（`Icon` | 渡されたもの、転送されたもの、デフォルト設定されたもののいずれであっても、参照先のコンポーネントをインライン展開します。    | 2 つのコンポーネント間の三項演算子は両方を `render_condition`        |
: がプロパティまたはローカル変数である `<Icon  :                                                                 : ガードの背後にレンダリングします。コンポーネント以外の値は `AE1047` を出力します。   :
: />`）                       :                                                                 :                                                  :
| 静的な JSX ルックアップ             | JSX 要素の `const` オブジェクト/配列テーブルを相互排他的な `render_condition`         | 文字列/数値のリテラル                                      |
: マップおよび配列（`{VIEWS[tab] ??   : ブランチに変換します。                                                     : キー、配列要素のプロジェクション（`STEPS[i].panel`）、および任意の `??` / :
: <Fallback />}`）            :                                                                 : `||` JSX フォールバックをサポートします。                        :

フックは常に、早期 `return` の前にコンポーネント本体の先頭で呼び出してください。早期リターンのガード節の後にフックを呼び出すと警告 `AE1071` が出力され、条件付きリターン分岐の内部でフックを宣言するとエラー `AE1071` が出力されます。

```jsx
import { memo, forwardRef } from "react";

// React.memo and forwardRef wrappers are unwrapped transparently at compile time
export const ActionButton = memo(
  forwardRef(({ label, variant = "primary", ...rest }, ref) => {
    return <Button ref={ref} variant={variant} {...rest} title={label} />;
  })
);
```

## サポートされているコレクションと文字列の式

Aether は、配列内包表記、静的オブジェクトの反復処理、および文字列と配列のメソッドを、ウェブ、Android、iOS で同一に評価されるネイティブの CEL AST 呼び出しに変換します。

| 式                          | コンパイル後の形式                | 動作                                                                                   |
| :------------------------- | :----------------------- | :----------------------------------------------------------------------------------- |
| `arr.map(fn)`,             | CEL 内包表記                 | `(item, index, array)` / `(acc, item, index, array)` パラメータ、識別子・オブジェクト（`({ id, name = |
: `arr.filter(fn)`,          :                          : "N/A" })`）・配列（`([k,                                                                  :
: `arr.reduce(fn, init?)`    :                          : v])`）の分割代入、および純粋なブロック本体（`const`/`let`、`if`/`switch`、境界付きループ、`return`）をサポートします。`init` :
:                            :                          : を省略すると最初の要素から畳み込みます（空の場合は `null`）。                                                   :
| `arr.find(fn)`,            | CEL 内包表記                 | `find` / `findLast` は一致した要素または `null` を返します。`findIndex` / `findLastIndex`            |
: `arr.findLast(fn)`,        :                          : は一致したインデックスまたは `-1` を返します。`some` と `every` は短絡評価を用いて真偽値を返します。                        :
: `arr.findIndex(fn)`,       :                          :                                                                                      :
: `arr.findLastIndex(fn)`,   :                          :                                                                                      :
: `arr.some(fn)`,            :                          :                                                                                      :
: `arr.every(fn)`            :                          :                                                                                      :
| `arr.flatMap(fn)`          | `concat` 上の CEL 内包表記     | 1 レベル平坦化します。リストの結果は結合され、スカラー値は保持されます。                                                |
| `[...a, x, ...b]`, `{      | `[].concat(a, [x], b)`,  | リストをリストリテラルに展開し、静的および動的なオブジェクト スプレッド（および計算されたプロパティ名）の両方をネイティブの CEL マップ式に直接変換します。     |
: ...obj, [k]\: v }`         : CEL マップマージ               :                                                                                      :
| `clsx(...)`,               | 静的クラスリストまたは CEL 文字列/三項演算 | コンパイル時に静的引数を畳み込み、動的な文字列、`&&` ガード、配列、`{ class: cond }` オブジェクトを変換します。                  |
: `classnames(...)`          :                          :                                                                                      :
| `helper(x)`（モジュールレベルのヘルパー） | インライン CEL または派生状態スロット    | `const` バインディング、`if (...) return` ガード、推移的なヘルパー呼び出しは CEL                              |
:                            :                          : にインライン展開され、命令型ヘルパーは実行時に導出されます。                                                       :
| `Object.keys(obj)`,        | コンパイル時に畳み込まれたリストまたは展開された | 値式と `.map(...)` JSX 子要素の両方で、静的オブジェクト リテラル、モジュール定数、転送されたプロパティ マップを畳み込みます。             |
: `Object.values(obj)`,      : JSX ノード                  :                                                                                      :
: `Object.entries(obj)`      :                          :                                                                                      :
| `arr.join(sep?)`,          | `join(arr, sep)`,        | `join` のデフォルトの区切り文字は `","` であり、`null` 要素は `""` としてレンダリングされます。                        |
: `str.split(sep)`           : `split(str, sep)`        :                                                                                      :
| `str.padStart(len,         | `padStart`, `padEnd`,    | ECMA-262 に準拠した UTF-16 コード単位のパディングと繰り返しを実行します。                                        |
: fill?)`, `str.padEnd(len,  : `repeat`                 :                                                                                      :
: fill?)`,                   :                          :                                                                                      :
: `str.repeat(count)`        :                          :                                                                                      :
| `strOrArr.at(i)`,          | `at(receiver, i)`,       | `at` は末尾からの負のインデックスをサポートします。`charAt` は範囲外の場合に `""` を返します。                            |
: `str.charAt(i)`            : `charAt(str, i)`         :                                                                                      :
| `strOrArr.indexOf(needle,  | `indexOf`, `concat`      | 部分文字列または厳密な要素インデックス検索（存在しない場合は `-1`）と、文字列または配列の連結を実行します。                             |
: from?)`,                   :                          :                                                                                      :
: `strOrArr.concat(...)`     :                          :                                                                                      :
| `parseInt(s, radix?)`,     | `parseInt`,              | 整数（基数 `2`〜`36` または `0x` 16 進数の自動検出）および浮動小数点数を解析し、ECMA-262                            |
: `Number.parseInt(...)`,    : `parseFloat`, CEL 数値述語   : 準拠の数値述語（`isNaN`、`isFinite`、`Number.isInteger`、`Number.isSafeInteger`）を評価します。         :
: `parseFloat(s)`,           :                          :                                                                                      :
: `isNaN(x)`, `isFinite(x)`, :                          :                                                                                      :
: `Number.isFinite(x)`,      :                          :                                                                                      :
: `Number.isInteger(x)`,     :                          :                                                                                      :
: `Number.isSafeInteger(x)`  :                          :                                                                                      :

## サポートされているフォーマット API

Aether は、数値および日時フォーマット式を、ホスト プラットフォームのネイティブ ロケール エンジン（ウェブでは `Intl`、Android では
`android.icu`、iOS では Foundation フォーマッタ）によって評価される宣言型 CEL
呼び出し（`formatNumber`、`formatDateTime`、`formatRelativeTime`、`formatList`、`toFixed`、`toExponential`、`toPrecision`）にコンパイルします。

| ソース API（JSX、Kotlin、または Dart）                                 | コンパイル後の CEL AST            | 動作とオプション                                                                                                                                                                                                                                                                   |
| :----------------------------------------------------------- | :------------------------- | :------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `formatNumber(n, presetOrOptions?)`                          | `formatNumber(n,           | アクティブなロケール（`sys.deviceLocale`、フォールバックとして `sys.locale`、または明示的な `locale` オプション）で数値または数値文字列をフォーマットします。文字列プリセット（`"decimal"`、`"integer"`、`"percent"`、`"compact"`、`"currency:<ISO-4217>"`）または `Intl.NumberFormat`                                                                |
:                                                              : presetOrOptions)`          : オプションマップ（`style`、`currency`、`currencyDisplay`、`unit`、`unitDisplay`、`notation`、`compactDisplay`、`signDisplay`、`useGrouping`、`minimumIntegerDigits`、`minimumFractionDigits`、`maximumFractionDigits`、`minimumSignificantDigits`、`maximumSignificantDigits`、`locale`）をサポートします。 :
| `n.toLocaleString(locale?, opts?)`（`Date` 以外のレシーバ）           | `formatNumber(n, opts ∪    | BCP 47 の `locale` 引数や `opts` マップを保持したまま `formatNumber` に変換されます。                                                                                                                                                                                                            |
:                                                              : {locale})`                 :                                                                                                                                                                                                                                                                            :
| `new Intl.NumberFormat(locale?, opts?).format(n)`            | `formatNumber(n, opts ∪    | インラインの `Intl.NumberFormat` インスタンス化と `.format(n)` を `formatNumber` に変換します。                                                                                                                                                                                                  |
:                                                              : {locale})`                 :                                                                                                                                                                                                                                                                            :
| `n.toFixed(digits?)` / `toFixed(n, digits?)`                 | `toFixed(n, digits)`       | ECMA-262 `Number.prototype.toFixed` に従ったロケール非依存の固定小数点フォーマット（小数点区切りは `"."`、桁区切りなし）。UI テキスト内で `toFixed` を連結すると（`'$' + x.toFixed(2)` など）、`aether-ux/prefer-format-number` lint ルールがトリガーされます。                                                                                  |
| `n.toExponential(digits?)`, `n.toPrecision(precision?)`      | `toExponential(n,          | ECMA-262 の `Number.prototype.toExponential` および `Number.prototype.toPrecision` に準拠したロケール非依存の指数表記および有効桁数フォーマット。                                                                                                                                                             |
:                                                              : digits)`, `toPrecision(n,  :                                                                                                                                                                                                                                                                            :
:                                                              : precision)`                :                                                                                                                                                                                                                                                                            :
| `formatDateTime(ts, presetOrOptions?)`                       | `formatDateTime(ts,        | エポック ミリ秒のタイムスタンプまたは ISO-8601 文字列をアクティブなロケールでフォーマットします。文字列プリセット（`"date"`、`"short"`、`"medium"`、`"long"`、`"full"`、`"time"`、`"datetime"`、`"relative"`、`"iso"`）または `Intl.DateTimeFormat`                                                                                        |
:                                                              : presetOrOptions)`          : オプションマップ（`dateStyle`、`timeStyle`、`year`、`month`、`day`、`weekday`、`hour`、`minute`、`second`、`hour12`、`timeZone`、`locale`）をサポートします。                                                                                                                                            :
| `new Date(ts).toLocaleString(locale?, opts?)`,               | `formatDateTime(ts, opts ∪ | `Date` のロケール フォーマット メソッドを `formatDateTime` に変換します。                                                                                                                                                                                                                         |
: `.toLocaleDateString(...)`, `.toLocaleTimeString(...)`       : {locale})`                 :                                                                                                                                                                                                                                                                            :
| `new Intl.DateTimeFormat(locale?, opts?).format(ts)`         | `formatDateTime(ts, opts ∪ | インラインの `Intl.DateTimeFormat` インスタンス化と `.format(ts)` を `formatDateTime` に変換します。                                                                                                                                                                                             |
:                                                              : {locale})`                 :                                                                                                                                                                                                                                                                            :
| `formatRelativeTime(value, unit, opts?)`                     | `formatRelativeTime(value, | 現在からの `value` `unit`（`"in 2 days"`、`"3 hr. ago"` など）をフォーマットします。`unit` は `year`、`quarter`、`month`、`week`、`day`、`hour`、`minute`、`second` のいずれかで、オプションは `numeric`（`"always"` または `"auto"`）、`style`（`long`、`short`、`narrow`）、および `locale` です。                                  |
:                                                              : unit, opts)`               :                                                                                                                                                                                                                                                                            :
| `new Intl.RelativeTimeFormat(locale?, opts?).format(value,   | `formatRelativeTime(value, | インラインの `Intl.RelativeTimeFormat` インスタンス化を `formatRelativeTime` に変換します。                                                                                                                                                                                                     |
: unit)`                                                       : unit, opts ∪ {locale})`    :                                                                                                                                                                                                                                                                            :
| `formatList(items, opts?)`                                   | `formatList(items, opts)`  | リストをローカライズされた文章（`"a, b, and c"`）に結合します。オプションは `type`（`conjunction`、`disjunction`、`unit`）、`style`（`long`、`short`、`narrow`）、および `locale` です。                                                                                                                                 |
| `new Intl.ListFormat(locale?, opts?).format(items)`          | `formatList(items, opts ∪  | インラインの `Intl.ListFormat` インスタンス化を `formatList` に変換します。                                                                                                                                                                                                                     |
:                                                              : {locale})`                 :                                                                                                                                                                                                                                                                            :
| `NumberFormat.getNumberInstance(locale?)` /                  | `formatNumber(n, opts)`    | Kotlin で、`java.text.NumberFormat` および `android.icu.text.NumberFormat` / `CompactDecimalFormat` のチェーン（`.apply { currency = ...; minimumFractionDigits = ... }` を含む）を `formatNumber` に変換します。                                                                                 |
: `getIntegerInstance` / `getPercentInstance` /                :                            :                                                                                                                                                                                                                                                                            :
: `getCurrencyInstance` / `CompactDecimalFormat.getInstance`   :                            :                                                                                                                                                                                                                                                                            :
: (`.format(n)`)                                               :                            :                                                                                                                                                                                                                                                                            :
| `String.format(locale?, fmt, n)` / `"%.2f".format(n)` /      | `formatNumber(n, opts)`    | Kotlin で、単一指定子の `"%.Nf".format(n)` および `String.format(locale?, "%.Nf", n)` を `formatNumber`（または桁区切りなしで `Locale.ROOT` が使用されている場合は `toFixed(n, N)`）に変換します。`"%,d"` と `"%d"` は `formatNumber(n, "integer")` に変換されます。                                                           |
: `"%,d".format(n)`                                            : または `toFixed(n, d)`        :                                                                                                                                                                                                                                                                            :
| `DateFormat.getDateInstance` / `getTimeInstance` /           | `formatDateTime(ts,        | Kotlin で、`DateFormat` ファクトリと `DateUtils.getRelativeTimeSpanString` を `formatDateTime` に変換します。                                                                                                                                                                              |
: `getDateTimeInstance` (`.format(ts)`),                       : presetOrOptions)`          :                                                                                                                                                                                                                                                                            :
: `DateUtils.getRelativeTimeSpanString(ts)`                    :                            :                                                                                                                                                                                                                                                                            :
| `DateUtils.getRelativeTimeSpanString(ts, now,                | `formatRelativeTime(...)`  | `now = System.currentTimeMillis()` の場合は自動単位の `'relative'` プリセットに変換され、それ以外の場合は `minResolution` に基づいて秒、分、時間、日、または `medium` 日付を選択します。                                                                                                                                         |
: minResolution)`                                              : / `formatDateTime(ts,      :                                                                                                                                                                                                                                                                            :
:                                                              : 'relative')`               :                                                                                                                                                                                                                                                                            :
| `RelativeDateTimeFormatter.getInstance(locale?).format(...)` | `formatRelativeTime(±q,    | Kotlin で、ICU の相対フォーマットを変換します（`LAST`/`NEXT` は数量に符号を付け、絶対単位は `numeric: "auto"` を使用します）。                                                                                                                                                                                      |
:                                                              : unit, opts)`               :                                                                                                                                                                                                                                                                            :
| `ListFormatter.getInstance(locale?, Type?,                   | `formatList(items, opts)`  | `Type.AND`/`OR`/`UNITS` を `conjunction`/`disjunction`/`unit` に、`Width.WIDE`/`SHORT`/`NARROW` を `long`/`short`/`narrow` にマッピングします。                                                                                                                                          |
: Width?).format(items)`                                       :                            :                                                                                                                                                                                                                                                                            :

### `.toLocaleString()` における `Date` と数値の曖昧性解消

JavaScript の `.toLocaleString()` は `Number.prototype` と `Date.prototype` の両方に存在するため、JSX コンパイラはコンパイル時にレシーバを判別します。

1. **`Date` レシーバ**: `new Date(x).toLocaleString(...)`、`.toLocaleDateString(...)`、`.toLocaleTimeString(...)`、日時を表す名前の識別子（`date`、`time`、`timestamp`、`createdAt`、`updatedAt`）、または日時キーを含むオプション リテラル（`dateStyle`、`timeStyle`、`year`、`month`、`day`、`weekday`、`hour`、`minute`、`second`、`timeZone`）は `formatDateTime` に変換されます。
2. **数値レシーバ**: その他すべてのレシーバ（`state.price.toLocaleString()`、`count.toLocaleString('de-DE')`、`(total * 1.08).toLocaleString('en-US', { style: 'currency', currency: 'USD' })` など）は `formatNumber` に変換されます。

## サポートされている i18n API

Aether は、`react-i18next` および Compose のリソース API を、`sys.locale` 内の画面のメッセージ カタログに対して解決される同じ `formatMessage(key, params)` バインディングにコンパイルします。カタログ、ロケール ネゴシエーション、RTL レイアウトの詳細については、[国際化](i18n)をご覧ください。

| ソース API | コンパイル後の形式 | 備考 |
| :--- | :--- | :--- |
| `useTranslation(ns?, { keyPrefix? })` | コンポーネントに `t` と `i18n` をバインド | 1 つの画面は単一のアクティブなロケールを持つため、`lng` は拒否されます。 |
| `t(key, opts?)`, `i18n.t(...)`, `Aether.i18n.t(...)` | `formatMessage(key, params)` | `count`、`ordinal`、`context`、`defaultValue`、`ns`、`ns:key`、セレクタ（`t($ => $.a.b)`）、および静的プレフィックス テンプレートをサポートします。 |
| `i18n.language`, `i18n.resolvedLanguage` | `sys.locale` | アクティブな BCP 47 ロケールタグを読み取ります。 |
| `i18n.dir()` / `i18n.dir("ar")` | `sys.dir` / 畳み込まれた `"rtl"` | 動的なタグ引数を渡すと `AE1058` が出力されます。 |
| `i18n.changeLanguage(tag?)` | `SET_LOCALE` アクション | ロケールの選択を永続化して再レンダリングします。不正な形式のリテラルタグは `AE2105` を出力します。 |
| `stringResource(Res.string.id, args...)` | `formatMessage(key, params)` | 位置引数は順番にプレースホルダにバインドされ、`"name" to v` は名前でバインドされます。 |
| `pluralStringResource(Res.plurals.id, count, args...)` | `formatMessage(key, { count, ... })` | CLDR の複数形カテゴリを解決します。 |
| `AppCompatDelegate.setApplicationLocales(...)` | `SET_LOCALE` アクション | 空のロケールリストを渡すとデバイス ロケールにリセットされます。 |
| `<Trans i18nKey values? components? count? context? ns? defaults? />` | `formatMessage` と `formatMessageRuns` を持つ `Text` | カタログタグ（`<b>`、`<strong>`、`<i>`、`<em>`、`<code>`、`<br/>`、`<link>`、`<0>`）は `components` マップを通じてテキストスパンにスタイルを適用します。 |
| `<Translation>`, `returnObjects`, `i18n.on`, `withTranslation`, `<I18nextProvider>` | 診断とともに拒否 | コンパイラ診断で、サポートされている代替 API が示されます。 |

## クロスプラットフォームの CSS アニメーションとキーフレーム

Aether は、標準の CSS `@keyframes` とアニメーション ユーティリティ クラスをネイティブのマルチプラットフォーム アニメーション トラックに変換します。

| パターン | コンパイルの動作 | ネイティブ モバイル ターゲット |
| :--- | :--- | :--- |
| `@keyframes <name> { 0% { ... } 100% { ... } }` | 型付きの `AnimationTrack` ストップ（不透明度、スケール、回転、平行移動、背景色）に解析されます。 | ウェブのスタイルシートに保持され、ネイティブのアニメーション設定にコンパイルされます。 |
| `.animate-pulse` | 無限パルス アニメーション（`opacity: 1 -> 0.5 -> 1`）。 | ネイティブの `rememberInfiniteTransition`（Compose）および `withAnimation`（SwiftUI）。 |
| `.animate-spin` | 無限 360 度回転（`transform: rotate(0deg) -> rotate(360deg)`）。 | ネイティブの `graphicsLayer` 回転（Compose）および `rotationEffect`（SwiftUI）。 |
| `.animate-ping` | 拡大スケールとフェード効果（`scale: 1 -> 2`、`opacity: 1 -> 0`）。 | ネイティブのマルチトラック スケールおよびアルファ アニメーション。 |
| `.animate-bounce` | 連続的な垂直バウンス（`transform: translateY(-25%)`）。 | ネイティブの Y 軸平行移動キーフレーム シーケンス。 |
| `animation: "pulse 2s ease-in-out infinite"` | マルチトラック キーフレーム仕様に解析されるショートハンド。 | ネイティブの Compose および SwiftUI の宣言型アニメーション ランタイム。 |

## ネイティブ モバイルでサポートされていない CSS セレクタ

Jetpack Compose と SwiftUI はグローバルな DOM ツリーではなくコンポーネントのプロパティからレイアウト ツリーを構築するため、複雑な CSS コンビネータはネイティブ ウィジェット ツリー間で解決できず、モバイル コンパイル時に除外されます。

| サポートされていないセレクタ | 例                    | 推奨される代替手段                            |
: パターン           :                      :                                      :
| :------------- | :------------------- | :----------------------------------- |
| **子コンビネータ**    | `.card > .title`     | `.card-title`                        |
:                :                      : を直接適用するか、複合クラス（`.card.title`）を使用します。 :
| **子孫コンビネータ**   | `div .title`         | フラットなユーティリティ クラスを対象の要素に直接適用します。      |
| **兄弟コンビネータ**   | `input + label`, `h1 | コンポーネントの状態バインディングまたは直接のクラス修飾子を使用します。 |
:                : ~ p`                 :                                      :
| **疑似要素**       | `.badge::before`,    | 明示的な子コンポーネント（`<Text>`、`<Box>`、または    |
:                : `.badge\:\:after`    : `<Image>`）をレンダリングします。                :
| **構造疑似クラス**    | `:nth-child()`,      | アイテムのインデックスに基づいて JSX、Kotlin、または Dart |
:                : `\:first-child`,     : で条件付きスタイルを適用します。                     :
:                : `\:has()`            :                                      :

## レスポンシブ デザイン: `@media`、`<picture>`、`useMedia`

Aether はビルド時にメディアクエリを解決するため、単一のスタイルシートでウェブ、Android、iOS 全体にわたってレスポンシブに対応できます。

* **`@media` ルール**: マルチプラットフォーム CSS 内のメディアクエリは、各ノード上の条件付きスタイルケースにコンパイルされます。ウェブ クライアントは標準の `@media` CSS ルールを受け取り、Android および iOS クライアントは現在のウィンドウサイズ、向き、カラースキームに対してスタイルケースを評価します。サポートされているクロスプラットフォーム機能は、`min-width`、`max-width`、`min-height`、`max-height`（`px` 単位）、`orientation`、および `prefers-color-scheme` です。
* **`<picture>`**: `<source media srcSet sizes type>` 子要素を持つ `<picture>` 要素は、ウェブではネイティブの `<picture>` をレンダリングし、Android および iOS ではレスポンシブ画像バインディングにコンパイルされます。ネイティブ モバイル デコーダがサポートしていない画像フォーマット（AVIF や JPEG XL など）はモバイルではスキップされ、`<img>` フォールバックが使用されます。ソース属性は静的な文字列である必要があります（`AE1085`）。
* **`useMedia(query)`**: 条件付きレンダリング（デスクトップのサイドバーをモバイルのボトムバーに切り替えるなど）のためのリアクティブな真偽値を返します。`style=`、`className=`、またはスタイル プロパティ内で `useMedia` を使用しないでください（`AE1086`）。代わりにスタイルシート内で `@media` ルールを記述してください。

ウェブ固有のメディア特性（`hover` や `pointer` など）は、Android および iOS では `false` と評価されます（`AE1054`）。フォント相対単位（`em` や `rem` など）のブレークポイントはエラー（`AE1055`）を出力するため、代わりに `px` を使用してください。

## `.web.css` によるウェブ専用スタイル

モバイルには適用されないウェブ固有の CSS ルール（CSS Grid、複雑なセレクタ、疑似要素など）がアプリケーションで必要な場合は、`.web.css` 拡張子を持つコンパニオン ファイルにそれらのルールを配置します。

`aether_app_config.json` で宣言された任意のスタイルシート（`styles/theme.css` など）について、ウェブ向けにビルドする際に対応する `styles/theme.web.css` ファイルが自動的に含められます。

```text
src/
└── styles/
    ├── theme.css        # Multi-platform styles (Web, Android, iOS)
    └── theme.web.css    # Web-only rules (CSS Grid, ::after, print styles)
```

`.web.css` ファイル内のルールはウェブ クライアント向けにバンドルされ、モバイルのコンパイル時には無視されます。

## `styles.dropped.css` による除外されたスタイルの確認

CSS コンパイラがモバイルのレイアウト ツリーに変換できないセレクタを検出すると、コンパイラ診断を出力し、除外されたルールを `dist/_aether/styles/styles.dropped.css` に書き出します。

```css
/* Aether CSS Transcoder: Dropped Selectors Report
 * The selectors below were found in shared *.css files but cannot be
 * mapped to native mobile layout engines (SwiftUI / Jetpack Compose).
 * - To make these styles cross-platform, use flat utility classes.
 * - For web-only styles, move them to a companion *.web.css file.
 */

/* Dropped: .card > h3 (Child combinator)
   Suggestion: Direct tree combinators are not supported on native mobile runtimes. Apply class '.card-title' directly or use compound class (such as '.card.title'). */
.card > h3 {
  font-size: 20px;
  font-weight: 600;
}

/* Dropped: .badge::after (Pseudo-element)
   Suggestion: Pseudo-elements cannot be mapped to native mobile view trees. Render an explicit child <Text>, <Box>, or <Icon> component instead, or move web-only decorative rules to a companion *.web.css file. */
.badge::after {
  content: "NEW";
  margin-left: 4px;
}
```

## 並列比較

次の例では、Aether プリミティブで記述された商品カードと標準の HTML マークアップを比較しています。どちらも同じマルチプラットフォーム レイアウト ツリーにコンパイルされます。

=== "Aether プリミティブ"

```jsx
import { Box, Stack, Text, Image, Button, useState } from 'aetherux';

export function ProductCard({ item }) {
  const [likes, setLikes] = useState(0);

  return (
    <Box
      style={{
        padding: 16,
        backgroundColor: "var(--color-surface)",
        borderRadius: 12,
      }}
    >
      <Stack direction="vertical" spacing={12}>
        <Image
          src={item.imageUrl}
          alt={item.title}
          style={{ width: "100%", height: 200, borderRadius: 8 }}
        />
        <Text style={{ fontSize: 18, fontWeight: "bold" }}>
          {item.title}
        </Text>
        <Text style={{ color: "var(--color-text-muted)" }}>
          Likes: {likes}
        </Text>
        <Button title="Like" onClick={() => setLikes(l => l + 1)} />
      </Stack>
    </Box>
  );
}
```

=== "標準の HTML マークアップ"

```jsx
import { useState } from 'aetherux';

export function ProductCard({ item }) {
  const [likes, setLikes] = useState(0);

  return (
    <div
      style={{
        padding: 16,
        backgroundColor: "var(--color-surface)",
        borderRadius: 12,
      }}
    >
      <div
        style={{
          display: "flex",
          flexDirection: "column",
          gap: 12,
        }}
      >
        <img
          src={item.imageUrl}
          alt={item.title}
          style={{ width: "100%", height: 200, borderRadius: 8, objectFit: "cover" }}
        />
        <h3 style={{ fontSize: 18, fontWeight: "bold", margin: 0 }}>
          {item.title}
        </h3>
        <p style={{ color: "var(--color-text-muted)", margin: 0 }}>
          {`Likes: ${likes}`}
        </p>
        <button onClick={() => setLikes(likes + 1)}>Like</button>
      </div>
    </div>
  );
}
```
