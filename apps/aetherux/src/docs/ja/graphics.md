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
title: "SVG と Canvas グラフィックス"
layout: "default"
---

Aether は、WebView を使用せずに Android、iOS、ウェブでネイティブにレンダリングされる 2 つの 2D グラフィックス プリミティブを提供します。

*   **`<svg>`** は宣言型です。アイコン、イラスト、ゲージ、および `<animate>` や `<animateTransform>`
    を伴うベクター グラフィックスに使用します（Compose では `Canvas` +
    `rememberInfiniteTransition`、SwiftUI では `TimelineView(.animation)` +
    `Canvas`、JSX では `<svg>`、Flutter では `CustomPaint` + `AnimationController`
    で記述します）。クライアントサイドのスクリプト実行は必要ありません。
* **`<canvas>` / `Canvas()`** はイミディエイト モードです。毎フレームでサーフェスを再描画する `onDraw` 関数を記述します。チャート、シミュレーション、スクラバー、プロシージャル描画に使用します。

視覚デザインを表現できる場合は `<svg>` を優先してください。ランタイムのオーバーヘッドが低く、スクリプトが無効な場合でも動作し、ウェブではブラウザのネイティブ SMIL アニメーションを使用します。

## アニメーション化された `<svg>`

`<svg>` 内の子要素として SMIL アニメーションを記述します。

\=== "Compose"

```kotlin
// 反復する InfiniteTransition が半径を駆動し、ktc が SVG <animate> に変換します。
val transition = rememberInfiniteTransition(label = "pulse")
val radius by
  transition.animateFloat(
    initialValue = 8f,
    targetValue = 22f,
    animationSpec =
      infiniteRepeatable(
        animation = tween(durationMillis = 750),
        repeatMode = RepeatMode.Reverse,
      ),
    label = "r",
  )

Canvas(modifier = Modifier.size(300.dp, 80.dp)) {
  drawCircle(
    color = Color(0xFF3B82F6),
    radius = radius,
    center = Offset(150f, 40f),
  )
}
```

\=== "SwiftUI"

```swift
// TimelineView が毎フレーム Canvas を再描画し、swc が 1 周期分の半径をサンプリングして SVG <animate> に変換します。
TimelineView(.animation) { timeline in
  Canvas { context, size in
    let phase =
      timeline.date.timeIntervalSinceReferenceDate
        .truncatingRemainder(dividingBy: 1.5) / 1.5
    let radius = 8 + 14 * (1 - abs(1 - 2 * phase))
    context.fill(
      Path(
        ellipseIn: CGRect(
          x: 150 - radius, y: 40 - radius, width: radius * 2, height: radius * 2)),
      with: .color(Color(red: 59 / 255, green: 130 / 255, blue: 246 / 255)))
  }
}
.frame(width: 300, height: 80)
```

=== "JSX"

```jsx
<svg viewBox="0 0 300 80" width="100%" height="100%">
  <circle cx={150} cy={40} r={8} fill="#3b82f6">
    <animate attributeName="r" values="8;22;8" dur="1.5s" repeatCount="indefinite" />
  </circle>
</svg>
```

\=== "Flutter"

```dart
// A repeating Tween drives the radius: dartc lowers it to SVG <animate>.
class PulseDotPainter extends CustomPainter {
  PulseDotPainter({required this.radius}) : super(repaint: radius);

  final Animation<double> radius;

  @override
  void paint(Canvas canvas, Size size) {
    canvas.drawCircle(
      const Offset(150, 40),
      radius.value,
      Paint()..color = const Color(0xFF3B82F6),
    );
  }

  @override
  bool shouldRepaint(covariant PulseDotPainter oldDelegate) => false;
}

// In a State with TickerProviderStateMixin: 8 -> 22 -> 8 every 1.5 s.
late final AnimationController _pulse = AnimationController(
  vsync: this,
  duration: const Duration(milliseconds: 750),
)..repeat(reverse: true);

CustomPaint(
  size: const Size(300, 80),
  painter: PulseDotPainter(
    radius: Tween<double>(begin: 8, end: 22).animate(_pulse),
  ),
)
```

アニメーション化された `<svg>` は、プラットフォーム間で次のように動作します。

* **Web**: SSR は標準の SVG マークアップを出力し、ブラウザが SMIL をネイティブに実行します。遅延読み込みされるランタイム モジュール（`svg_motion`、SMIL を含むページでのみ読み込まれます）は、ハイドレーション時にアニメーションを `t = 0` で同期し、SVG が画面外にあるとき、ブラウザタブが非表示のとき、またはユーザーが視差効果を減らす設定にしているときにアニメーションを一時停止します。
* **Android と iOS**: Rust コアが SMIL 補間を評価し、SVG をバイナリの `AE2D` ディスプレイ リストにコンパイルして、ホスト プラットフォームが毎フレーム再生します。
* **サポートされていないトリガー**: イベントベースの `begin` 属性（`begin="click"` など）はコンパイラによって拒否されます（`AE1066`）。代わりに `0s` や `250ms` などの数値の時間オフセットを使用してください。
* **SVG ごとの制限**: SVG フレームごとに評価される `<animate>` および `<animateTransform>` 要素は最大 256 個（`SECURITY_SVG_MAX_ANIMATIONS`）であり、`<g>` / `<svg>` のネストは最大 32 レベル（`SECURITY_SVG_MAX_DEPTH`）までコンパイルされます。

## `<canvas>` と `onDraw`

プロシージャルな 2D グラフィックスを描画するには、JSX で `<canvas>`、Compose で `Canvas(...)`、Dart で
`CustomPaint` と `CustomPainter` を使用します。

\=== "Compose"

```kotlin
Canvas(
  modifier = Modifier.size(300.dp, 120.dp),
  animate = true,
) {
  val path = Path()
  for (x in 0..300 step 6) {
    val y = 60f + sin(x * 0.05f + t * 3f) * 32f
    if (x == 0) path.moveTo(x.toFloat(), y) else path.lineTo(x.toFloat(), y)
  }
  drawPath(
    path = path,
    color = Color(0xFF10B981),
    style = Stroke(width = 2.dp.toPx()),
  )
}
```

\=== "SwiftUI"

```swift
ScriptCanvas(
  animate: true,
  targetFps: 120,
  onDraw: """
    (ctx, frame, state) => {
      ctx.clearRect(0, 0, frame.width, frame.height);
      ctx.strokeStyle = '#10b981';
      ctx.lineWidth = 2;
      ctx.beginPath();
      for (let x = 0; x <= frame.width; x += 6) {
        const y = frame.height / 2 + Math.sin(x * 0.05 + frame.t * 3) * 32;
        if (x === 0) ctx.moveTo(x, y); else ctx.lineTo(x, y);
      }
      ctx.stroke();
    }
  """
)
.frame(width: 300, height: 120)
```

=== "JSX"

```jsx
<canvas
  width={300}
  height={120}
  animate={true}
  targetFps={120}
  onDraw={(ctx, frame, state) => {
    ctx.clearRect(0, 0, frame.width, frame.height);
    ctx.strokeStyle = "#10b981";
    ctx.lineWidth = 2;
    ctx.beginPath();
    for (let x = 0; x <= frame.width; x += 6) {
      const y = frame.height / 2 + Math.sin(x * 0.05 + frame.t * 3) * 32;
      if (x === 0) ctx.moveTo(x, y);
      else ctx.lineTo(x, y);
    }
    ctx.stroke();
  }}
>
  Sine wave animation
</canvas>
```

\=== "Flutter"

```dart
// A painter a repeating AnimationController drives compiles to an animated
// <canvas>: paint() runs every frame and the controller's value is its phase.
class SineWavePainter extends CustomPainter {
  SineWavePainter(this.animation) : super(repaint: animation);

  final Animation<double> animation;

  @override
  void paint(Canvas canvas, Size size) {
    final phase = animation.value * 2 * math.pi;
    final wave = Path();
    for (var x = 0.0; x <= size.width; x += 6) {
      final y = size.height / 2 + math.sin(x * 0.05 + phase) * 32;
      if (x == 0) {
        wave.moveTo(x, y);
      } else {
        wave.lineTo(x, y);
      }
    }
    canvas.drawPath(
      wave,
      Paint()
        ..color = const Color(0xFF10B981)
        ..style = PaintingStyle.stroke
        ..strokeWidth = 2,
    );
  }

  @override
  bool shouldRepaint(covariant SineWavePainter oldDelegate) => false;
}

// In a State with TickerProviderStateMixin: one period every 2π/3 s.
late final AnimationController _wave = AnimationController(
  vsync: this,
  duration: const Duration(milliseconds: 2094),
)..repeat();

Semantics(
  label: 'Sine wave',
  child: CustomPaint(size: const Size(300, 120), painter: SineWavePainter(_wave)),
)
```

### Canvas のプロパティ

次の表に、`<canvas>` / `Canvas()` でサポートされているプロパティを示します。

```props
- name: onDraw
  type: "(ctx, frame, state, props) => void"
  required: true
  description: イミディエイト モードの描画コールバック。

- name: "width, height"
  type: "number"
  default: "300, 150"
  description: 論理的な描画サイズ。レイアウト シフトを防ぐため、最初のフレームの前にアスペクト比を確保します。

- name: animate
  type: "boolean"
  default: "inferred"
  description: 継続的に再描画します。省略した場合、`onDraw` が `frame.t`、`frame.dt`、`frame.frameCount`、または `frame.pointer` を読み取ると自動的に有効になります。

- name: targetFps
  type: "number"
  default: "120"
  description: アニメーション時のフレームレートの上限（`30`、`60`、`120`）。

- name: watch
  type: "string[]"
  default: "inferred"
  description: 変更時に再描画をトリガーする状態キー。省略した場合、コンパイラは `state.<key>` の読み取りからそれらを推論します。

- name: "children / fallbackText"
  type: "string"
  description: スクリーン リーダーに公開され、スクリプトが無効な場合に表示されるフォールバック テキスト。
```

Compose では、`Canvas { ... }` の末尾ラムダ内で標準の `DrawScope` 呼び出し（`drawRect`、`drawLine`、`drawCircle`、`Path`、`drawPath`）を直接記述します（`size`、`center`、`t` がスコープ内で利用可能です）。JSX および SwiftUI では、`onDraw` は `(ctx, frame, state) => { ... }` を受け取るか、キャンバス コンテキスト経由で描画します。

### `onDraw` のコントラクト

ランタイムは、次のルールに従ってフレームごとに 1 回 `onDraw(ctx, frame, state, props)` を呼び出します。

* **毎フレームでサーフェス全体を再描画する**: すべてのフレームは、デフォルトの `ctx` 状態を持つ透明なサーフェスから開始されます。
* **`onDraw` を読み取り専用に保つ**: `state` と `props` は凍結（フリーズ）されたビューであり、変更するとエラーがスローされます。`onDraw` 内で `setState`、`Aether.write`、`Aether.storage`、`fetch`、`setTimeout`、`setInterval`、またはプラグイン API を呼び出すとコンパイル エラー（`AE2106`）になり、ランタイムでも失敗します。ユーザー入力に応じて状態を変更するには、`onPointerUp` や `onClick` などのイベント ハンドラを `<canvas>` にアタッチしてください。
* **Canvas ごとの状態は `frame.scratch` のみに保持する**: モバイルのスクリプト エンジンはフレーム間でリセットされる可能性があり、信頼されていないウェブルートはサンドボックス化された iframe 内で実行されるため、クロージャ変数やモジュール変数がフレーム間で維持される保証はありません。フレームをまたぐ状態には `frame.scratch` を使用してください。
* **フレームごとの実行制限内に収める**: フレームが実行バジェット（[実行制限](#execution-limits)を参照）を超えた場合、ランタイムはそのフレームを破棄し、前のフレームを画面に保持します。
* **モバイルでのパイプライン化された別スレッド レンダリング**: Android と iOS では、アニメーションする Canvas は UI スレッド外で実行され、スクリプト スレッドが次のフレームを描画している間に、前の vsync 用に完了したフレームを表示します。バジェットはフレームあたりスクリプト スレッドの CPU 時間で 16 ms であるため、10 ms の描画であれば UI スレッドを停滞させることなく 60fps でスムーズに動作します。アニメーションしない Canvas は表示前に同期的に描画されます。
* **モバイルでの適応型フレームレート ステップダウン**: Android または iOS で、`onDraw` が 8 フレーム連続してフレーム間隔の 70% を超えた場合、Canvas はフレームレートを半分に下げます（たとえば 120fps から 60fps へ、さらに長い間隔の 90% を超える場合は 30fps へ）。その後、描画時間が 2 秒間、より速い間隔の 50% 未満に収まると元のフレームレートに戻ります。`frame.dt` は常に、描画されたフレーム間の実際の経過時間を報告します。

### `frame` オブジェクト

`onDraw` に渡される `frame` 引数は凍結されており、次のプロパティを含んでいます。

```props
- name: "width, height"
  type: "number"
  description: `width` および `height` プロパティに一致する論理的な幅と高さ。

- name: dpr
  type: "number"
  description: デバイス ピクセル比。論理座標で描画してください。プラットフォームが自動的にスケーリングします。

- name: "t, dt"
  type: "number"
  description: Canvas がマウントされてからの経過秒数（`t`）と、前の描画フレームからの経過秒数（`dt`）。

- name: frameCount
  type: "number"
  description: この Canvas でこれまでに描画された合計フレーム数。

- name: pointer
  type: "{ x: number; y: number; isDown: boolean; velocityX: number; velocityY: number }"
  description: 論理座標でのポインタ座標と速度（短縮エイリアス: `down`、`vx`、`vy`）。

- name: scratch
  type: "Float64Array"
  description: フレーム間で維持される 2,048 個の数値（16 KiB、`CANVAS_SCRATCH_BYTES`）からなる `Float64Array`。スプリング、パーティクル、スムージングに使用します。

- name: format
  type: "{ number, dateTime, toFixed }"
  description: "ロケールに対応したフォーマッタ: `format.number(value, options?)`、`format.dateTime(ts, options?)`、および `format.toFixed(value, digits)`。UI の他の部分と同じロケール エンジンを使用します。"
```

### サポートされている `ctx` API

`ctx` パラメータは、`CanvasRenderingContext2D` のクロスプラットフォーム サブセットを実装しています。

* **状態**: `save`、`restore`。
* **変換**: `translate`、`rotate`、`scale`、`transform`、`setTransform`、`resetTransform`。
* **パス**: `beginPath`、`closePath`、`moveTo`、`lineTo`、`quadraticCurveTo`、`bezierCurveTo`、`arc`、`arcTo`、`ellipse`、`rect`、`roundRect`、`fill(fillRule?)`、`stroke`、`clip(fillRule?)`、および SVG の `d` パス文字列用の `drawPath(svgPathData)`。
* **図形**: `clearRect`、`fillRect`、`strokeRect`、`fillRoundRect(x, y, w, h, rx, ry?)`。
* **テキスト**: `fillText`、`strokeText`、`measureText`。
* **線**: `setLineDash`、`getLineDash`。
* **グラデーション**: `createLinearGradient`、`createRadialGradient`、および `addColorStop(offset, color)`。
* **プロパティ**: `fillStyle`、`strokeStyle`、`lineWidth`、`lineCap`、`lineJoin`、`miterLimit`、`lineDashOffset`、`globalAlpha`、`globalCompositeOperation`、`font`、`textAlign`、`textBaseline`、`shadowColor`、`shadowBlur`、`shadowOffsetX`、`shadowOffsetY`、および読み取り専用の `width` と `height`。

色には、任意の CSS カラー文字列、デザイントークン（`var(--color-primary)`）、または `currentColor` を指定できます。

モバイルでは、`measureText` は一意のフォントと文字列の組み合わせごとに 1 回プラットフォームに問い合わせ、結果をキャッシュします。1 つのフレームで 32 個を超える未キャッシュの計測が要求された場合、残りの呼び出しではそのフレームに対して推定幅が使用され、次のフレームで正確なプラットフォーム計測値がキャッシュされます。

### 除外されている Canvas API

ピクセルを読み戻す API、外部リソースを読み込む API、またはフィンガープリンティングを可能にする API はサポートされていません。次のいずれかのメソッドを呼び出すと、コンパイル エラー `AE2106` が出力され、ランタイムで `TypeError` がスローされます。

* `getImageData`、`putImageData`、`createImageData`
* `drawImage`、`createPattern`
*   `isPointInStroke`
* `toDataURL`、`toBlob`
* `ctx.filter`

画像を Canvas と合成するには、`<Box>` 内で `<canvas>` の背面または前面に `<Image>` を重ねて配置してください。

### 実行制限

フレームがコマンド数またはバイト数の制限に達すると、そのフレーム内の以降の描画呼び出しは無視され、それ以前のコマンドは保持されます。`onDraw` が例外をスローしたり時間バジェットを超過したりした場合、Canvas は前のフレームを保持します。

次の表に、プラットフォーム間で適用されるフレームごとの実行制限を示します。

| 制限 | 値 | 定数 |
| :--- | :--- | :--- |
| フレームあたりの描画時間（同期） | 4 ms | `SECURITY_CANVAS_EXECUTION_CEILING_MS` |
| フレームあたりの描画時間（Android および iOS のアニメーション Canvas） | スクリプト スレッド CPU 時間 16 ms（実時間 64 ms） | `SECURITY_CANVAS_PIPELINED_CPU_BUDGET_MS`, `SECURITY_CANVAS_PIPELINED_WALL_CEILING_MS` |
| フレームあたりの描画コマンド数 | 4,096 | `SECURITY_CANVAS_MAX_COMMANDS` |
| フレームあたりのディスプレイ リスト サイズ | 64 KiB | `SECURITY_CANVAS_MAX_BYTES` |
| フレームあたりのループ反復回数（モバイル） | 4,096 | `SECURITY_CANVAS_MAX_LOOP_ITERATIONS` |
| フレームあたりの再帰深度（モバイル） | 16 | `SECURITY_CANVAS_MAX_RECURSION_DEPTH` |
| フレームあたりのグラデーション数 | 256 | `SECURITY_CANVAS_MAX_GRADIENTS` |
| グラデーションあたりのカラーストップ数 | 32 | `CANVAS_MAX_GRADIENT_STOPS` |
| `setLineDash` のエントリ数 | 16 | `CANVAS_MAX_DASH_ENTRIES` |
| `save()` のネスト深度 | 64 | `SECURITY_CANVAS_MAX_SAVE_DEPTH` |
| スクラッチ バッファ サイズ | 16 KiB（2,048 個の `Float64` 値） | `CANVAS_SCRATCH_BYTES` |

### モーション、表示状態、ユーザー補助

* **視差効果を減らす（Reduced motion）**: ユーザーが視差効果を減らす設定（iOS の「視差効果を減らす」、Android の「アニメーションを無効化」、またはウェブの `prefers-reduced-motion`）を有効にすると、時間駆動のアニメーションは停止し、Canvas は `t = 0` のフレームをレンダリングします。`t = 0` のフレーム単体でも意味のあるコンテンツが伝わるように設計してください。
* **画面外およびバックグラウンドでの一時停止**: アニメーション化された Canvas と SVG は、画面外にあるとき、ブラウザタブが非表示のとき、またはモバイルアプリがバックグラウンドに移行したときに一時停止し、再び表示されると自動的に再開します。
* **スクリーン リーダー**: 支援技術が Canvas の内容を読み上げられるよう、子要素（`children`）または `fallbackText` を介してわかりやすいフォールバック テキストを提供してください。

### 信頼されていないルート

ウェブでは、信頼されていないルートの `onDraw` コールバックはサンドボックス化された iframe 内で実行され、ホストページが canvas 要素上で再生する描画コマンドを記録します。同じコントラクトと実行制限が適用されるほか、次の 3 つの追加の分離ルールが適用されます。

* 記録される座標とパラメータは 32 ビット浮動小数点数としてシリアライズされます（モバイルと同一）。
* サンドボックスが 250 ms 以内に応答しない場合、Canvas は一時停止し、最後にレンダリングされたフレームを保持します。
* ページ上のすべてのサンドボックス化された Canvas が `watch` キーを宣言または推論している場合、ホストページはそれらのトップレベル状態キーのみをサンドボックスに転送します。監視対象外の状態キーを読み取ると `undefined` が返され、`watch` に追加すべきキー名を示す警告がコンソールに 1 回だけ出力されます。

モバイルでは、信頼されていない描画関数は、信頼されたルートから分離された独立したスクリプト レルム内で実行されます。

## Lottie と 3D ネイティブ ビュー パッケージ

After Effects で作成されたベクター アニメーションやインタラクティブな 3D/XR ビューポート向けに、Aether は 2 つの公式ファーストパーティ ネイティブ ビュー パッケージを提供しています。

* **`@aether/lottie`（`<Lottie>` / `Lottie()`）**: Android では `lottie-compose`、iOS では `lottie-ios`、ウェブでは `lottie-web` を介して、Bodymovin JSON（`.json`）および `dotLottie`（`.lottie`）ベクター アニメーションをネイティブに再生します。
* **`@aether/three-live`（`<ThreeLive>` / `ThreeLive()`、`<xr-live>`）**: ウェブ（`<three-live>` WebGL2/WebXR）、Android（Filament）、iOS（RealityKit）全体でインタラクティブな 3D シーンと GLB/glTF アセットをレンダリングします。

これらは組み込みプリミティブではなくモジュール式の[ネイティブ ビュー](native_views)であるため、`aether_app_config.json` の `native_views` 配下で宣言してください。完全なプロップ スキーマ、再生コントロール、およびプラットフォーム設定の詳細については、それぞれのソース パッケージ（`native_views/lottie/` および `native_views/three-live/`）を参照してください。
