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
title: "デザイントークンとテーマ設定"
layout: "default"
---

Aether は、W3C 準拠のデザイントークン アーキテクチャを使用して、Android、iOS、ウェブ全体でカラー、タイポグラフィ、シェイプ、スペーシング、モーションを管理します。コンパイラはデザイントークンをモバイル上のネイティブ テーマモデルとウェブ上の CSS カスタム プロパティに変換するため、ファイルを手動で変更することなく外部のデザインツールからエクスポートされたトークンをマッピングできます。

## デザイントークンのアーキテクチャ

Aether は、アプリケーションの `src/styles/` ディレクトリにある 2 つのファイルを使用して、ブランドのトークン定義をフレームワークの内部構造から分離します。

* `src/styles/tokens.json`: W3C Design Tokens Community Group（DTCG）形式に従って生のデザイン値を定義するデザイントークン辞書。
* `src/styles/tokens.map.json`: 外部のデザイントークンのパスを Aether のシステムスロットに接続するエイリアス マッピング ファイル。

### W3C デザイントークン形式

トークン定義では、標準の `$type` および `$value` スキーマを使用します。ダークモードのカラーパレットなどのモード バリエーションは、`modes` プロパティを使用して定義します。

```json
{
  "$schema": "https://aetherux.dev/schemas/tokens.v1.json",
  "sys": {
    "color": {
      "primary": {
        "$type": "color",
        "$value": "#4F46E5",
        "$description": "High-emphasis brand action color",
        "modes": {
          "dark": "#818CF8"
        }
      },
      "surface": {
        "$type": "color",
        "$value": "#FFFFFF",
        "modes": {
          "dark": "#18181B"
        }
      },
      "on-surface": {
        "$type": "color",
        "$value": "#18181B",
        "modes": {
          "dark": "#F4F4F5"
        }
      }
    },
    "shape": {
      "corner-small": { "$type": "dimension", "$value": 6 },
      "corner-medium": { "$type": "dimension", "$value": 12 },
      "corner-full": { "$type": "dimension", "$value": 9999 }
    },
    "spacing": {
      "xs": { "$type": "dimension", "$value": 4 },
      "sm": { "$type": "dimension", "$value": 8 },
      "md": { "$type": "dimension", "$value": 16 }
    },
    "motion": {
      "duration-normal": { "$type": "duration", "$value": "0.2s" },
      "easing-standard": { "$type": "cubicBezier", "$value": [0.4, 0.0, 0.2, 1.0] }
    }
  }
}
```

### ハイコントラスト モード

カラートークンの `modes` オブジェクトに `highContrast`（および任意で `highContrastDark`）を追加すると、アクセシブルなハイコントラスト値を提供できます。ユーザーがデバイスでコントラスト強調を有効にした場合（Android 14 以降のコントラスト設定、iOS の「コントラストを上げる」、またはウェブの `prefers-contrast: more`）、Aether はこれらのオーバーライドを自動的に適用します。

```json
"outline": {
  "$type": "color",
  "$value": "#CBD5E1",
  "modes": {
    "dark": "#3F3F46",
    "highContrast": "#000000",
    "highContrastDark": "#FFFFFF"
  }
}
```

ランタイムは、アクティブなテーマとコントラストの各組み合わせに対して、次の順序でトークン値を解決します。

| アクティブなモード | 解決される値 |
| :--- | :--- |
| ライト | `$value` |
| ダーク | `modes.dark`（省略時は `$value`） |
| ライト、ハイコントラスト | `modes.highContrast`（省略時は `$value`） |
| ダーク、ハイコントラスト | `modes.highContrastDark`、または `modes.highContrast`（`modes.dark` が省略されている場合）、または `modes.dark`、または `$value` |

スタイル定義では、`sys.theme` の三項演算子よりもデザイントークンを優先してください。トークンは 1 回の描画パスでテーマとコントラスト モードを切り替えますが、インラインの三項演算子は再評価が必要になり、レイアウト ペイロードですべての分岐を送信し、ハイコントラスト設定に自動的に適応しません。コンパイラは、`style` または `className` 属性内で `sys.theme` の三項演算子を検出すると、診断 `AE1084` を出力します。スタイル以外のロジックでは、式から `sys.contrast`（`"more"` または `"normal"`）を読み取ることができます。ウェブでは、Aether は初回描画前に `<html data-contrast="more|normal">` を設定し、テスト時には `?contrast=more` または `?contrast=normal` クエリ パラメータでオーバーライドできます。

### システム トークンスロット

Aether コンポーネントは、プラットフォーム間で標準化されたトークンスロット（`color.*`、`space.*`、`radius.*`、`text.*`、`shadow.*`）を参照します。次の表に、主要なシステム トークンスロットと生成される CSS カスタム プロパティを示します。

| トークンパス | カテゴリ | 説明 | ウェブ CSS 変数 |
| :--- | :--- | :--- | :--- |
| `color.primary` | カラー | 主要なブランド アクション カラー | `--color-primary` |
| `color.on-primary` | カラー | `color.primary` の上に描画されるコンテンツのカラー | `--color-on-primary` |
| `color.surface` | カラー | 基本コンテナおよび背景カラー | `--color-surface` |
| `color.on-surface` | カラー | サーフェス上の主要なテキストおよびアイコンのカラー | `--color-on-surface` |
| `color.on-surface-variant` | カラー | 補助的なテキストおよび控えめなアイコンのカラー | `--color-on-surface-variant` |
| `color.border` | カラー | 構造的なボーダーおよびディバイダー | `--color-border` |
| `radius.sm` | シェイプ | 入力欄、チップ、チェックボックス用の小サイズの角丸半径 | `--radius-sm` |
| `radius.md` | シェイプ | カードやダイアログ用の中サイズの角丸半径 | `--radius-md` |
| `radius.full` | シェイプ | スイッチやセグメント コントロール用のピル型の角丸半径 | `--radius-full` |
| `space.2` | スペーシング | コンパクトな要素パディング（8px） | `--space-2` |
| `space.4` | スペーシング | 標準のコンテナ パディング（16px） | `--space-4` |
| `text.base` | タイポグラフィ | 標準の本文フォントサイズ（16px） | `--text-base` |
| `text.sm` | タイポグラフィ | コンパクトな本文フォントサイズ（14px） | `--text-sm` |
| `shadow.sm` | エレベーション | コンテナの控えめなドロップシャドウ | `--shadow-sm` |
| `shadow.md` | エレベーション | カードやオーバーレイの中程度のドロップシャドウ | `--shadow-md` |

## トークン マッピングの設定

デザインシステムやサードパーティ ツールでは、独自の命名階層が使用されることがよくあります。デザインツールのエクスポート内でトークン名を変更する代わりに、`src/styles/tokens.map.json` で外部のトークンパスを Aether のシステムスロットにマッピングできます。

### 外部デザイントークンのマッピング

次の `tokens.map.json` ファイルは、カスタム デザインシステムのキーを Aether のシステム トークンスロットにマッピングします。

```json
{
  "$schema": "https://aetherux.dev/schemas/tokens.map.v1.json",
  "mappings": {
    "Global.Brand.Primary500": "color.primary",
    "Global.Brand.White": "color.on-primary",
    "Semantic.Light.Surface.Default": "color.surface",
    "Semantic.Light.Text.Primary": "color.on-surface",
    "Radius.Small": "radius.sm",
    "Radius.Medium": "radius.md",
    "Layout.Spacing.16": "space.4"
  }
}
```

コンパイル時に、Aether は `tokens.map.json` を読み取り、`tokens.json` ファイルから各スロットを解決します。`tokens.map.json` で省略されたスロットは、組み込みのデフォルト値にフォールバックします。

### 外部ツールからのトークンのインポート

Figma（Tokens Studio）、Style Dictionary、または Material Theme Builder からトークンをインポートするには、次の手順に従います。

1. デザインツールからデザイントークンを JSON ファイルとしてエクスポートします。
2. エクスポートしたファイルを Aether プロジェクトの `src/styles/tokens.json` にコピーします。
3. エクスポートしたトークンパスを Aether のシステムスロットにマッピングするように `src/styles/tokens.map.json` を更新します。
4. `bin/aether build` を実行して、すべてのターゲット プラットフォーム向けに更新されたテーマファイルを生成します。

## マルチプラットフォームのテーマ出力

`bin/aether build` を実行すると、コンパイラはトークン マッピングを解決し、プラットフォーム固有のテーマ アーティファクトを生成します。

```
src/styles/tokens.json + tokens.map.json
                  │
                  ▼
         bin/aether build
                  │
 ┌────────────────┼────────────────┬────────────────┐
 ▼                ▼                ▼                ▼
Web            Android            iOS             SDUI
tokens.css    AppTheme.kt    AppTheme.swift    tokens.json
```

* **ウェブ（`tokens.css`）**: ダークモードとハイコントラスト モードのオーバーライドを含む CSS カスタム プロパティを `dist/_aether/styles/tokens.css` に出力します。
* **Android（`AppTheme.kt`）**: Jetpack Compose の `MaterialTheme` カラースキームとタイポグラフィ設定を出力します。
* **iOS（`AppTheme.swift`）**: ライト、ダーク、ハイコントラストのバリエーションを解決する SwiftUI の `Color` およびトークン定義を出力します。
* **サーバー駆動 UI（`tokens.json`）**: モバイル クライアントが Over-The-Air（OTA）のテーマ更新に使用するコンパクトな JSON バンドルを出力します。

## レイアウトでのデザイントークンの適用

JSX、Compose、Dart のすべてで、インライン スタイルや修飾子からデザイントークンを参照できます。

\=== "Compose"

```kotlin
Column(
  modifier = Modifier
    .background(AetherTheme.colors.surface, RoundedCornerShape(12.dp))
    .border(1.dp, AetherTheme.colors.border, RoundedCornerShape(12.dp))
    .padding(16.dp),
  verticalArrangement = Arrangement.spacedBy(4.dp),
) {
  Text(
    "Adaptive theme card",
    color = MaterialTheme.colorScheme.onSurface,
    fontWeight = FontWeight.Bold,
    fontSize = 16.sp,
  )
  Text(
    "Styling updates automatically when switching light, dark, and high-contrast modes.",
    color = MaterialTheme.colorScheme.onSurfaceVariant,
    fontSize = 14.sp,
  )
}
```

\=== "SwiftUI"

```swift
VStack(alignment: .leading, spacing: 4) {
  Text("Adaptive theme card")
    .font(.system(size: 16, weight: .bold))
    .foregroundStyle(AetherTheme.colors.text)
  Text("Styling updates automatically when switching light, dark, and high-contrast modes.")
    .font(.system(size: 14))
    .foregroundStyle(AetherTheme.colors.textMuted)
}
.padding(16)
.background(AetherTheme.colors.surface)
.cornerRadius(12)
.border(AetherTheme.colors.border, width: 1)
```

=== "JSX"

```jsx
<VStack
  style={{
    backgroundColor: "var(--color-surface)",
    padding: "var(--space-4)",
    borderRadius: "var(--radius-md)",
    border: "1px solid var(--color-border)",
    gap: "var(--space-1)",
  }}
>
  <Text
    style={{
      color: "var(--color-on-surface)",
      fontWeight: "bold",
      fontSize: 16,
    }}
  >
    Adaptive theme card
  </Text>
  <Text
    style={{
      color: "var(--color-on-surface-variant)",
      fontSize: 14,
    }}
  >
    Styling updates automatically when switching light, dark, and high-contrast modes.
  </Text>
</VStack>
```

\=== "Flutter"

```dart
final colors = Theme.of(context).colorScheme;
Container(
  padding: const EdgeInsets.all(16),
  decoration: BoxDecoration(
    color: colors.surface,
    borderRadius: BorderRadius.circular(12),
    border: Border.all(color: colors.outline, width: 1),
  ),
  child: Column(
    spacing: 4,
    crossAxisAlignment: CrossAxisAlignment.start,
    children: [
      Text(
        'Adaptive theme card',
        style: TextStyle(
          color: colors.onSurface,
          fontWeight: FontWeight.bold,
          fontSize: 16,
        ),
      ),
      Text(
        'Styling updates automatically when switching light, dark, and high-contrast modes.',
        style: TextStyle(
          color: colors.onSurfaceVariant,
          fontSize: 14,
        ),
      ),
    ],
  ),
)
```

## クロスプラットフォーム CSS スタイルシートの作成

インライン スタイルに加えて、標準の CSS を使用して共有スタイルシートを作成できます。Aether の CSS コンパイラは、これらのルールをモバイル上のネイティブな Jetpack Compose および SwiftUI のスタイリング モデルと、ウェブ上のスコープ付き CSS に変換します。

次の表に、すべてのプラットフォームでサポートされている CSS セレクタをまとめます。

| セレクタの種類 | 構文の例 | コンパイル時の動作 |
| :--- | :--- | :--- |
| **クラスセレクタ** | `.card { padding: 16px; }` | 一致する `className` を持つ要素のネイティブ ビュー スタイリングに直接マッピングされます。 |
| **複合クラスセレクタ** | `.btn.primary { background: #1a73e8; }` | 両方のクラスを宣言している要素（`className="btn primary"`）のスタイルをマージします。 |
| **インタラクション状態** | `.card:hover`、`.btn:active`、`input:focus` | SwiftUI と Jetpack Compose のネイティブなタッチ、フォーカス、ポインタ状態ハンドラにコンパイルされます。 |
| **HTML タグセレクタ** | `button`、`input`、`select`、`h1`–`h6`、`p`、`a`、`table` | 対応する Aether コンポーネント プリミティブおよびタイポグラフィ要素を対象とします。 |
| **キーフレームとアニメーション** | `@keyframes spin { ... }`、`.animate-spin` | Jetpack Compose の `rememberInfiniteTransition` と SwiftUI の宣言的アニメーションにコンパイルされます。 |
| **デザイントークン参照** | `var(--color-primary)`、`var(--space-4)` | ライト、ダーク、ハイコントラストの各モードでアクティブなデザイントークンに動的に解決されます。 |

モバイル CSS セレクタの制約やコンパイラ プロファイルの詳細については、[React と Compose の互換性](compatibility)をご覧ください。

## `theme.css` でアプリにテーマを適用する

Aether 自身のスタイルシートが提供するのは、構造とデザイントークンです。レイアウト、 オーバーレイ、ユーザー補助、そして各コンポーネント
バリアントを着色するトークン ロールが含まれます。コントロールの見た目は、アプリのテーマ `src/styles/theme.css` から決まります。

ファイル                                        | レイヤ      | 内容
:------------------------------------------ | :------- | :--
`src/styles/tokens.json`                    | `tokens` | デザイントークン（色、余白、角丸、タイポグラフィ）
`src/styles/theme.css`（+ `theme.web.css`）   | `theme`  | コンポーネントの見た目（ボタンのサイズ、入力欄のボックス、バッジとチップの形状、本文）
`src/styles/global.css`（+ `global.web.css`） | `app`    | アプリ独自のクラスと画面

バンドラは規約により `global.css` の隣にある `theme.css` を見つけ、Android、iOS、 Flutter、ウェブの `theme`
レイヤ（`@layer components, theme, app`）にコンパイルします。
テーマのルールはフレームワークの構造を上書きし、`global.css` のルールは詳細度に 関係なくテーマを上書きします。`bin/aether init`
は Aether のデフォルト テーマ （`core/styles/aether-theme.css`）を新しいアプリにコピーします。編集、置き換え、
削除のいずれも可能です。`theme.css` がない場合、コントロールはプラットフォーム 本来の見た目（Android では Material 3、iOS
では SwiftUI、ウェブではブラウザ標準） のままになります。

markdown のドキュメント サイトのシェルも同じように分かれています。構造（バー、レール、
スクロール、ブレークポイント）は `components` に、見た目はテーマのルールの後の `theme`
にあるため、テーマのボタンや入力欄のサイズがシェル自身のコントロールのサイズを変えることは
ありません。シェルのスタイルは `global.css` から変更します。

### トークンでバリアントのスタイルを変更する

コンポーネント バリアントは見た目ではなくトークン ロールです。 `.ae-button-primary` は
`--button-primary-bg`、`--button-primary-fg`、 `--button-primary-border`
を読み取り、これらはセマンティック カラー （`--color-primary`、`--color-on-primary`）にフォールバックします。破壊的な
ボタンは `--color-error` と `--color-on-error` に、バッジは `--badge-<variant>-*` に、チップは
`--chip-<variant>-*` に従います。Android、iOS、 Flutter は同じセマンティック トークンから同じバリアントを描画するため、
`tokens.json` のトークンを変更するだけで全プラットフォームのブランドを変更できます。

```json
{
  "color": {
    "primary": { "$type": "color", "$value": "#7C3AED", "modes": { "dark": "#A78BFA" } },
    "error": { "$type": "color", "$value": "#E11D48", "modes": { "dark": "#FB7185" } }
  }
}
```

セマンティック パレットを変えずに特定のバリアントだけに独自の色を付けるには、
そのロール トークンを `tokens.json` に定義します。すべてのプラットフォームがこれを
読み取ります。ウェブは `var(--button-secondary-bg, ...)` のフォールバック チェーンで、
Android、iOS、Flutter はバリアントを描画するときに読み取ります。

```json
{
  "button": {
    "secondary": {
      "bg": { "$type": "color", "$value": "#EDE9FE", "modes": { "dark": "#2E1065" } },
      "fg": { "$type": "color", "$value": "#5B21B6", "modes": { "dark": "#DDD6FE" } }
    }
  }
}
```

`theme.css` や `global.css` でバリアント クラスに色を付けないでください
（`.ae-button-secondary { background-color: ... }`）。そのルールを読むのはウェブだけです。
コンパイラはこれを警告し（`AE5009`）、代わりに定義すべきロール トークンを示します。
