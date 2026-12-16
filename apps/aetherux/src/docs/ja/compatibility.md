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
title: "ダイアレクトの違いと Lean モード"
sidebar_title: "ダイアレクトの違い"
description: "スタンドアロン検証と Aether ランタイムのインポート規則、コンパイラ プロファイル、スクリプトを無効化した Lean ビルド、およびサポートされている Compose、SwiftUI、JSX、Flutter の言語要素について説明します。"
layout: "default"
---

Aether は Jetpack Compose、SwiftUI、JSX、Flutter の宣言的 UI
サブセットを純粋な Rust で単一のネイティブ レイアウト プロトコルに
コンパイルします。このリファレンスでは、スタンドアロン検証と Aether
ランタイム アプリのインポート規則の違い、コンパイラ プロファイルと
モバイル向け Lean ビルドの設定方法、および変換される言語機能を確認
できます。A2UI v1.0 および A2UI Express については、
[ライブ A2UI サーフェスをストリーミングする](a2ui)を参照してください。

## スタンドアロン検証と Aether ランタイムのインポート規則

インポートの記述方法は、ファイルが Aether ランタイムなしの既存アプリ
で実行されるか、Aether バンドルにコンパイルされるかによって異なり
ます。

| モード | インポートと拡張の規則 | 診断 |
| :--- | :--- | :--- |
| **スタンドアロン検証**（`--standalone` または `standalone: true`） | 通常のフレームワーク インポート（`import React, { useState } from "react"`、`import SwiftUI`、`androidx.compose.*`、`package:flutter/material.dart`）を維持します。`@Screen`、`AetherTheme`、`Color(hex:)`、および未インポートの JSX グローバルは使用しないでください。 | Aether 専用構文を `AE2119` として検出し、フレームワークの標準イディオムを提示します。`AE1093` および `AE6001` 〜 `AE6003` は抑制されます。 |
| **Aether ランタイム**（埋め込み `AetherHost` またはスタンドアロン Aether アプリ） | Compose、SwiftUI、Flutter は標準の UI インポートを使用します。**JSX はデフォルトでインポート不要です**。フック（`useState`、`useMemo`、`useCallback`、`useRouter`、`useSession`、`useStorage`、`useQuery`、`useEntity`、`useTranslation`、`useTool`）とプリミティブ（`<VStack>`、`<HStack>`、`<Box>`、`<Text>`、`<Button>`、`<Icon>`、`<McpApp>`）はアンビエント グローバル（`ambient.d.ts`）として提供されます。 | 冗長な `'react'` や `'aetherux'` のインポートは `AE1032` を出力します。`'react-router-dom'`、`'react-i18next'`、`'clsx'`、`'lucide-react'` の移行シムは受け入れられますが、任意の npm UI パッケージは `AE1004` を出力します。 |

## コンパイラ プロファイル

診断のしきい値を制御するには、`aether_app_config.json` で
`compiler.profile` を設定します（または `aether build` に
`--profile` を渡します）。

```json
{
  "compiler": {
    "profile": "parity"
  }
}
```

| プロファイル | 動作 | 使用場面 |
| :--- | :--- | :--- |
| **`permissive`** | 致命的な構文エラーまたは設定エラー（`FATAL`）のみで失敗します。 | ローカルでの迅速なプロトタイピングや探索的なリファクタリング。 |
| **`parity`** *（デフォルト）* | 致命的エラーおよびコンパイル エラー（`total_errors > 0`）で失敗し、警告は通過します。 | 日常的な機能開発。 |
| **`strict`** | エラーまたは警告が 1 件でもある場合（`total_errors > 0` または `total_warnings > 0`）に失敗します。 | 本番リリースビルドおよび CI ゲート検査。 |

## Lean ビルド（`"scripting": "disabled"`）

デフォルトでは、モバイル ランタイムは手続き型のイベント クロージャや
ヘルパー スクリプトを実行するために Boa JavaScript エンジンを
組み込みます。画面が宣言的 UI、CEL 式、および組み込みアクションのみ
を使用する場合は、`aether_app_config.json` でスクリプトを無効化
します（または `aether build --scripting disabled` を渡します）。

```json
{
  "scripting": "disabled"
}
```

スクリプトを無効化すると、Android、iOS、Flutter で軽量なネイティブ
コアがリンクされ、圧縮サイズで `1.5 - 1.6 MB` 削減されます（モバイル
全体の追加サイズは `2.4 - 3.3 MB`）。

*   **宣言的アクションは引き続き動作**: `SetState`、`ToggleState`、
    `Navigate`、`Back`、`OpenUrl`、`ServerAction`、`Parallel` は、
    JavaScript なしですべてのプラットフォーム上でネイティブに実行
    されます。
*   **手続き型クロージャの除去（`AE2101`、`AE2102`）**: 宣言的 AST
    コマンドに変換できないハンドラは除去され（`AE2101`）、画面レベル
    の `script_module` ヘルパーは省略されます（`AE2102`）。機能が
    暗黙的に欠落しないよう、どちらも `parity` および `strict` では
    エラーになります。
*   **ルートの信頼レベルとは独立**: スクリプトが有効な場合、
    `sandbox.trusted_routes` 外の信頼できないルートでもスクリプトは
    引き続き実行されますが、モバイルでは Boa 内、ウェブでは `null`
    オリジンの `<iframe>` 内に隔離され、イベント トリガーあたり最大
    8 コマンドに制限されます（`AE1040`）。

## JSX の HTML 要素と属性の変換

JSX 内の標準 HTML 要素と ARIA 属性は、ウェブ SSR 用のセマンティック
タグを保持したまま、マルチプラットフォーム ノードに変換されます。

| HTML または属性 | 変換後のノードまたは動作 | 備考 |
| :--- | :--- | :--- |
| `<div>`、`<section>`、`<main>`、`<article>`、`<header>`、`<footer>`、`<nav>`、`<aside>`、`<form>` | `<Box>`（`<form>` は `role="form"` を設定し、送信ボタンをバインド） | セマンティック タグ、または `<VStack>` と `<HStack>` を優先してください。 |
| `<span>`、`<label>`、`<p>`、`<h1>`〜`<h6>` | `<Text>`（`<h1>`〜`<h6>` は `a11yHeadingLevel` に `1` 〜 `6` を設定） | ウェブではインラインの `<span>` とブロックの `<p>` のセマンティクスを維持します。 |
| `<button>`、`<input>`、`<textarea>`、`<select>` | `<Button>`、`<Input>`、`<TextArea>`、`<Picker>`、`<Checkbox>`、`<RadioButton>`、`<DatePicker>` | 制御された `<Input value={x} onChange={...} />` は、ランタイム クロージャなしのネイティブ双方向状態バインディングに変換されます。 |
| `<a href>`、`<Link href>` | インタラクティブ リンク（アプリ内ルートは `Navigate`、外部 URL は `OpenUrl`） | `target="_blank"` と `Navigate` ハンドラを組み合わせると `AE1075` が出力されます。 |
| `<img>`、`<picture>`、`<video>`、`<audio>` | `<Image>`、レスポンシブ画像バインディング、`<Video>`、`<Audio>` | `<picture>` 内の `<source>` 属性は静的文字列である必要があります（`AE1085`）。[コンポーネントとレイアウト](components)を参照してください。 |
| `<iframe>` | `<HTML>` サンドボックス化ウェブ ビューポート | `src`、`srcDoc`、`params`、`sandbox`、`title` を保持します。[ネイティブビュー](native_views#embed-sandboxed-html-and-iframes)を参照してください。 |
| `<svg>`、`<canvas>` | ベクター `AE2D` ディスプレイ リストまたは手続き型 `<Canvas>` | [コンポーネントとレイアウト](components#svg-and-2d-canvas)を参照してください。 |
| `<table>`、`<thead>`、`<tbody>`、`<tfoot>`、`<tr>`、`<th>`、`<td>` | ネイティブのテーブル コンテナとセル（`colSpan`、`rowSpan`、`scope="col"` または `"row"`） | 無効な `scope`（`AE1045`）または span（`AE1046`）は診断を出力します。 |
| `aria-label`、`alt`、`role`、`aria-hidden`、`aria-description`、`aria-level` | `a11yLabel`、`a11yRole`、`a11yHidden`、`a11yHint`、`a11yHeadingLevel` | TalkBack、VoiceOver、ARIA、および Flutter の `Semantics` にマッピングされます。 |
| `lang="..."` または `lang={...}` | `language_tag` を設定し、デフォルト フォーマッタのロケールをスコープ指定 | `lang` スコープ内のランタイム フォーマッタ オプションは `AE2504` を出力します。 |

JSX テキスト内のリテラルの波括弧や TeX 数式（`$x^{2}$`、
`\frac{a}{b}`）はエスケープしてください。エスケープされていない TeX
の波括弧は `AE1101` を出力します（`aether fix` で自動修復可能）。

## フックとコンポーネント パターン

| パターン | コンパイラの動作 | 制約と診断 |
| :--- | :--- | :--- |
| `function Comp(p)` および `const Comp = (p) => ...` | レキシカル スコープのキャプチャとインスタンスごとの状態を伴い、モジュールおよびファイル境界を越えてインライン展開されます | コンポーネントは `function` または `const` で宣言してください（`let` や `var` は不可、`AE1047`）。再帰コンポーネントは `AE1057` を出力します。 |
| `React.memo(Comp)` および `forwardRef((p, ref) => ...)` | コンパイル時にアンラップされ、`ref` は呼び出し元の `ref` プロパティをバインドします | `useMemo` と `useCallback` もリアクティブな CEL バインディングと AST アクションにアンラップされます。 |
| 早期リターンの `if` / `else` および `switch` | 相互排他的な `render_condition` ブランチを合成し、到達不能な静的ブランチを除去します | すべてのフックは早期 `return` より前に呼び出してください。ガードの後や `const` 以外の本体ステートメントの後のフックは `AE1071` を出力します。 |
| 残余プロパティ（`...rest`）、JSX スプレッド（`{...rest}`）、コンポーネント プロパティ（`<IconSlot />`） | 静的に既知のプロパティ マップを展開し、ソース順で `style` をマージし、コンポーネント値のプロパティをインライン展開します | 展開できない動的スプレッドは `AE1070` を出力し、`children` をプロパティとネストされた子要素の両方で指定すると `AE1072` を出力します。 |
| 静的な JSX ルックアップ マップ（`{VIEWS[tab] ?? <Fallback />}`） | JSX 要素の `const` オブジェクトまたは配列表を `render_condition` ブランチに変換します | 文字列および数値キー、射影（`STEPS[i].panel`）、ならびに `??` または `\|\|` フォールバックをサポートします。 |
| `useEffect(fn, [])` および `useLayoutEffect(fn, [])` | 空の依存配列を持つエフェクトをノードの `onAppear` に、クリーンアップを `onDisappear` に変換します（`AE1027`） | 空でない依存配列は `AE1002` を出力し、スクリプト モジュール内のフックは `AE2107` を出力します。 |

## 式、フォーマット、レスポンシブ クエリ

式はネイティブの CEL AST にコンパイルされ、Android、iOS、ウェブ、
Flutter 上で同一に評価されます。

*   **コレクションと文字列**: `.map`、`.filter`、`.flatMap`、
    `.reduce`、`.find`、`.findLast`、`.findIndex`、
    `.findLastIndex`、`.some`、`.every` は分割代入と純粋なブロック
    本体（`const`、`let`、`if`、`switch`、境界付きループ、`return`）
    をサポートします。配列およびオブジェクトのスプレッド
    （`[...a, b]`、`{ ...obj, [k]: v }`）、`clsx` / `classnames`、
    静的な `Object.keys` / `values` / `entries`、`.join`、`.split`、
    `.padStart`、`.padEnd`、`.repeat`、`.at`、`.charAt`、
    `.indexOf`、`.concat`、`parseInt`、`parseFloat`、および
    `Number.*` 述語はすべて CEL にコンパイルされます。複数引数の
    `new Date(y, m, ...)` はプラットフォーム間で一貫して UTC として
    評価されます（`AE1079`）。
*   **ロケール対応のフォーマット**: `formatNumber`、
    `formatDateTime`、`formatRelativeTime`、`formatList`、`Intl.*`
    フォーマッタ、`.toLocaleString()`（コンパイル時に `Date`
    レシーバと数値レシーバを判別）、ならびに Kotlin の
    `NumberFormat`、`DateFormat`、`RelativeDateTimeFormatter`、
    `ListFormatter`、単一指定子の `"%.2f".format(n)` は、ネイティブ
    の `android.icu`、Apple Foundation、ウェブの `Intl`、Flutter の
    `intl` 呼び出しに変換されます。
*   **レスポンシブな `@media` と `useMedia`**: スタイルシートの
    `@media` ルールは、`min-width`、`max-width`、`min-height`、
    `max-height`（単位は `px`。`em` と `rem` は `AE1055` を出力）、
    `orientation`、および `prefers-color-scheme` をサポートします
    （ウェブ専用の `hover` と `pointer` はモバイルでは `false` と
    評価され、`AE1054` を出力）。`useMedia(query)` は条件付き
    レンダリングにのみ使用してください。`style` や `className` 内で
    使用すると `AE1086` が出力されます（代わりに `@media` ルールを
    優先してください）。

## 次のステップ

*   [コンポーネントとレイアウト](components)で、Aether 固有の
    コンポーネント、アイコン、メディア、グラフィックスを確認する。
*   [テーマとスタイル](theming)で、CSS ルール、アニメーション、
    `.web.css` ファイルを確認する。
*   [状態、ストレージ、フォーム](state)で、状態スコープと CEL
    バインディングを確認する。
