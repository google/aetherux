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
title: "既知の制限事項"
sidebar_title: "既知の制限事項"
description: "Aether が意図的にまだ合わせていない動作、その理由、代わりにすべきこと: モーション、ジェスチャー、スクロールビュー、コンパイラの対応範囲。"
layout: "default"
---

Aether はすべてのクライアントでプラットフォームネイティブな動作を目指して
いますが、いくつかのケースは意図的に未対応のままです。修正のコストが
そのケースの必要性に見合わないか、プラットフォームの API を待っているため
です。各項目では、何が起きるか、その理由、代わりにすべきことを説明します。

アプリに影響する項目があれば、[issue を登録](https://github.com/google/aetherux/issues)
して、何を作っているかを教えてください。実際のユースケースが優先度を
上げます。制限が修正されると、その項目はこのページから削除されます。

## モーションとトランジション

### hover と pressed の色の変化は完了バッチに加わらない

**クライアント:** Android、iOS、Flutter。

hover や pressed 状態による色の変化はアニメーションしますが、ノードの
`onTransitionComplete` バッチには数えられません。独自の hover 色を持つ
テキストは、祖先の色のタイミングでアニメーションします。ベース色の変化
(状態やクラスの変更によるもの)は通常どおりバッチに加わります。

**代わりに:** hover や pressed の色の変化に `onTransitionComplete` の
アクションをつなげないでください。後で何かを実行する必要がある場合は、
状態から変化を起こします。

### 一部のテキスト経路では色がアニメーションしない

**クライアント:** Flutter、iOS。

Flutter では、リッチテキストの計測経路、`WidgetSpan` の中、編集可能な
リッチテキストでは、テキストの色がアニメーションしません。iOS では、色が
アニメーション中のテキストは、その間だけ高速テキストレンダラーを使いません。
見た目は同じですが、コストが上がります。

**代わりに:** 色をアニメーションさせるときは、プレーンテキストを使います。

### Crossfade と AnimatedContent の描画順序とタイミング

**ソース:** 分岐するコンテンツを持つ Compose の `Crossfade` /
`AnimatedContent`。

出ていくブランチと入ってくるブランチは重ねるボックスの中で重なりますが:

*   ソースで後にあるブランチが上に描画されます。Compose では入ってくる
    コンテンツが上に描画されます。これが目立つのは、新しいコンテンツが
    不透明な古いコンテンツの上をスライドするときだけです。
*   入場と同じプロパティをアニメーションする退場は、入場のタイミングを
    使います。そのため `AnimatedContent` のデフォルト指定は、フェード
    アウトしてからフェードインするのではなく、クロスディゾルブになります。
*   方向によってアニメーションを選ぶ `transitionSpec` は、常に最初の
    ブランチを使います。
*   Flutter では、ボックスはすぐに新しいブランチのサイズになります。

**代わりに:** 上をスライドするトランジションでは、ブランチの背景を透明に
するか、最後に上に来るべきブランチがソースで後になるように並べます。

### 中断された CSS トランジションは速度ゼロから再開する

**クライアント:** Web。

CSS トランジションとして動くスプリングが途中で中断されると、静止状態から
やり直します。JavaScript のスプリング経路とすべてのネイティブクライアント
は速度を保ちます。CSS トランジションは初速度を表現できません。

### `@starting-style` には対応していない

**クライアント:** すべて(CSS ソースから)。

`@starting-style` ルールは無視されます。入場アニメーションは `enterFrom`
(JSX)またはコンパイルしたソースの入場トランジションから来ます。

**代わりに:** `enterFrom` と `exitTo` を使います。

## ジェスチャーとスクロールビュー

### Flutter の折りたたみヘッダーは描画されたもので、`SliverAppBar` ではない

**クライアント:** Flutter。

折りたたみヘッダーは Aether が描画し、Material 3 のサイズと動作に従います
が、Flutter 自身の `SliverAppBar` ではありません。Aether のスクロール
ビューは自分の `ScrollController`(インデックススクロール、スクロール連動の
状態、トリガー用)を持ち、`CustomScrollView` はそれを共有できません。

### enter-always と固定ヘッダーでの iOS の大きなタイトル

**クライアント:** iOS。

折りたたみヘッダーは、UIKit がその動作に対応している場合、大きなタイトル
付きのネイティブのナビゲーションバーを使います。`ENTER_ALWAYS` と `PINNED`
の大きなタイトルの動作は、`UINavigationBar` にどちらもないため、描画した
ヘッダーになります。

### iOS と Flutter のフリングの予測は共通の式を使う

**クライアント:** iOS、Flutter。

フリングの終わる位置は、プラットフォーム自身のヘルパーではなく Aether の
共通の式で予測します。計測上の差はネイティブとの比較で 0.08% 以内です。

### スクロール連動の状態を持つスクロールビューは iOS のフラットレンダラーを使わない

**クライアント:** iOS。

スクロール連動の状態キーを書き込むスクロールビューは、より高速なフラット
レンダラーではなく、通常の SwiftUI の経路でレンダリングされます。動作は
同じで、レンダリングのコストだけが異なります。

## コンパイラの対応範囲

これらの構文はコンパイルできますが、書いたとおりのモーションや
ジェスチャーにはなりません。画面は表示され、値はアニメーションせずに
切り替わります。コンパイラが判別できる場合は、`AE2002` 警告を出します。

| ソース | 変換されないもの | 代わりに使うもの |
| :--- | :--- | :--- |
| Flutter | イベントハンドラーから操作する `AnimationController`、`SpringSimulation`(painter を動かす繰り返しのコントローラーは変換されます) | 暗黙的アニメーション(`AnimatedContainer`、`AnimatedOpacity` など) |
| Compose | `updateTransition` | `animate*AsState`、`AnimatedVisibility`、`AnimatedContent` |
| Compose、Flutter | スクロールトランジション(変換元になる標準のイディオムがない) | JSX(`scrollTransition`)または SwiftUI(`.scrollTransition`)で書く |
| SwiftUI、Flutter | ノードのサイズに対する割合で指定するスナップ位置 | JSX または Compose の割合のアンカー |
| Compose | ノードのサイズの割合にアンカーしたドラッグにはドラッグの境界がない | ドラッグを制限する dp のアンカー |
| SwiftUI | `let` / `@Binding` 経由で子ビューに届く `withAnimation`、入れ子の `withAnimation` ブロック、ビューのプロパティを変更しないブロック | 子に `.animation(_:value:)` をつけるか、アニメーションする状態をそれを描画するビューに置く |

## 次のステップ

*   各ソース言語が対応する構文は
    [ダイアレクトの違いと Lean モード](compatibility)で確認する。
*   アニメーションとトランジションは[テーマとスタイル](theming)で確認する。
