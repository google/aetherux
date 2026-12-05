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
title: "テーマとスタイル"
sidebar_title: "テーマとスタイル"
description: "W3C デザイントークン（tokens.json と tokens.map.json）、ライト・ダーク・ハイコントラストモード、theme.css レイヤー、CSS ルール、カスタムフォント、ベクターアイコン。"
layout: "default"
---

Aether は W3C Design Tokens（`src/styles/tokens.json`）と
クロスプラットフォーム CSS（`src/styles/theme.css` および
`global.css`）を、ウェブ向けの CSS カスタムプロパティとともに、
Compose、SwiftUI、Flutter のネイティブテーマモデルに
コンパイルします。

## W3C デザイントークンとコントラストモード

`src/styles/tokens.json` で、`$type`、`$value`、および任意の
`modes`（`dark`、`highContrast`、`highContrastDark`）を使用して
ブランドトークンを定義します。

```json
{
  "$schema": "https://aetherux.dev/schemas/tokens.v1.json",
  "color": {
    "primary": {
      "$type": "color",
      "$value": "#4F46E5",
      "modes": { "dark": "#818CF8" }
    },
    "surface": {
      "$type": "color",
      "$value": "#FFFFFF",
      "modes": { "dark": "#18181B" }
    },
    "border": {
      "$type": "color",
      "$value": "#CBD5E1",
      "modes": {
        "dark": "#3F3F46",
        "highContrast": "#000000",
        "highContrastDark": "#FFFFFF"
      }
    }
  }
}
```

*   **コントラストとテーマの解決**: クライアントは 1 回の描画パスで、
    ライト、ダーク、ハイコントラストの各値（Android 14 の
    コントラスト設定、iOS の「コントラストを上げる」、ウェブの
    `prefers-contrast: more` または `?contrast=more`、Flutter の
    `MediaQueryData.highContrast`）を切り替えます。`style` や
    `className` 内で `sys.theme` の三項演算子を使用したり
    （`AE1084`）、トークンが適した箇所に色リテラルをハードコード
    したりしないでください（`AE1030`）。監査項目の `AE6203`、
    `AE6301`、`AE6302` は、WCAG AA のコントラスト比とゴールデン
    画像の色の一致を検証します。
*   **外部トークンのエイリアス（`tokens.map.json`）**: エクスポート
    されたキー名を変更せずに、Tokens Studio や Style Dictionary の
    パスを Aether のスロット（`color.primary`、`color.on-primary`、
    `color.surface`、`color.on-surface`、
    `color.on-surface-variant`、`color.border`、`radius.sm`、
    `radius.md`、`radius.full`、`space.2`、`space.4`、`text.base`、
    `text.sm`、`shadow.sm`、`shadow.md`）にマッピングできます
    （不明なトークン参照は `AE5008` で検出されます）。

```json
{
  "$schema": "https://aetherux.dev/schemas/tokens.map.v1.json",
  "mappings": {
    "Global.Brand.Primary500": "color.primary",
    "Semantic.Light.Surface.Default": "color.surface",
    "Radius.Medium": "radius.md"
  }
}
```

`aether build` を実行すると、`AppTheme.kt`（Android）、
`AppTheme.swift`（iOS）、`dist/_aether/styles/tokens.css`（Web）、
および OTA トークンバンドルが生成されます。

## スタイルシートレイヤーとバリアントロールトークン

Aether はスタイルシートを 3 つのカスケードレイヤー
（`@layer components, theme, app`）の順に適用します。

| ファイル | レイヤー | 用途 |
| :--- | :--- | :--- |
| `src/styles/tokens.json` | `tokens` | セマンティックパレット、余白、角丸、タイポグラフィ、シャドウ。 |
| `src/styles/theme.css` (+ `theme.web.css`) | `theme` | コンポーネントのサイズ、入力フィールドの枠、バッジやチップの形状、文章のデフォルトスタイル（プラットフォーム標準のコントロール外観を維持する場合は `theme.css` を削除します）。 |
| `src/styles/global.css` (+ `global.web.css`) | `app` | アプリ固有のユーティリティクラスとコンポーネントクラス。詳細度に関係なく `theme` を上書きします。 |

Android、iOS、Web、Flutter のすべてにパレットを反映させるには、
`tokens.json` のロールトークン（`button.secondary.bg` や
`button.secondary.fg`、`badge.<variant>.*`、`chip.<variant>.*`
など）を使ってコンポーネントバリアントのスタイルを変更します。CSS で
`.ae-button-*` クラスに直接色を設定すると、ウェブのみに反映され、
警告 `AE5009` が出力されます。

## クロスプラットフォーム CSS ルールと診断

共有の `.css` ファイルはネイティブのビュー修飾子とアニメーションに
コンパイルされます。

*   **共有 `.css` でサポートされる機能**: フラットクラス
    （`.card`）、複合クラス（`.btn.primary`）、インタラクション状態
    （`:hover`、`:active`、`:focus`）、HTML タグセレクタ
    （`button`、`input`、`h1`–`h6`、`p`、`a`、`table`）、トークン
    参照（`var(--color-primary)`）、キーフレームアニメーション
    （`@keyframes`、`.animate-pulse`、`.animate-spin`、
    `.animate-ping`、`.animate-bounce`）。
*   **ウェブ専用ルール（`.web.css`）**: 結合子（`.card > h3`、
    `div .title`、`input + label`）、擬似要素（`::before`、
    `::after`）、構造擬似クラス（`:nth-child`、`:has`）、または
    CSS Grid テンプレートは、同じディレクトリに `.web.css`
    ファイルを作成して記述してください。共有 `.css` で使用すると
    `AE5000` から `AE5005` が出力され、除外されたルールが
    `dist/_aether/styles/styles.dropped.css` に書き出されます。
*   **スタイルバインディングの診断**: `AE1024` と `AE1048` は
    モバイルで除外されるウェブ専用または型なしのインラインスタイル
    プロパティを検出し、`AE1067` と `AE1068` は未サポートまたは
    近似される値（`fit-content` や `clamp()` など）を検出します。
    `AE1077` は `style` ではなく `className` に `StyleSheet.create`
    オブジェクトを渡した場合を検出し、`AE5006` と `AE5007` は動的な
    `className` 式に制約がない場合やスタイル分岐の上限を超えた
    場合に警告を出します。

## カスタムフォントとベクターアイコンバンドル

*   **カスタム `@font-face` ファミリー**: グローバルスタイルシートで
    `@font-face` ルールを宣言し（ネイティブクライアント向けに
    `.woff2` と併せて `.ttf` または `.otf` のソースを含めます）、
    `tokens.json`（`font.sans` または `font.mono`）からその
    ファミリーを参照します。`aether build` は Android
    （`assets/aether_fonts/`）および iOS バンドル登録向けにフォント
    ファイルを `dist/_aether/bundles/aether_fonts/` にステージング
    します（`AetherFonts.fontFileResolver` でカスタマイズ可能）。
*   **アプリランチャーアイコンとカスタム SVG**: ランチャーアイコンと
    ファビコンには `aether_app_config.json` で `"app_icon"` を設定し、
    ページ内のベクターアイコンは `"icons"` の下で設定します。

```json
{
  "app_icon": "src/assets/app_icon.svg",
  "icons": {
    "material": { "include": ["rocket_launch", "bolt"] },
    "custom": {
      "dir": "src/icons",
      "entries": {
        "brand_mark": { "src": "src/icons/brand_mark.svg", "tint": "original" }
      }
    }
  }
}
```

`"tint": "current"`（デフォルト）は単色 SVG を前景色に追従させ、
`"tint": "original"` は複数色のブランド塗りをそのまま維持します。
`AE1102` と `AE1103` のアイコンルールについては、
[コンポーネントとレイアウト](components#icons-material-symbols-and-custom-svgs)
をご覧ください。

## 次のステップ

*   [国際化と RTL](i18n)で、レイアウトのローカライズと RTL 余白の
    反転を行う。
*   [ダイアレクトの違いと Lean モード](compatibility)で、サポート
    される `@media` クエリを確認する。
