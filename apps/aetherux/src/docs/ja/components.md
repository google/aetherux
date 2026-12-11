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
title: "コンポーネントとレイアウト"
sidebar_title: "コンポーネントとレイアウト"
description: "ダイアレクト間のコンポーネント対応表、Aether 固有のプリミティブ（LazyView、Suspense、Icon、useTool、McpApp）、ジェスチャー、メディア、2D グラフィックスのルール。"
layout: "default"
---

標準のレイアウトコンテナ、タイポグラフィ、ボタン、フォーム入力、
ダイアログは、通常の Jetpack Compose、SwiftUI、JSX、
Flutter の構文に従います（実行可能なサンプルは、ライブの
[Compose](/compose/00_overview_hub)、
[SwiftUI](/swiftui/00_overview_hub)、
[JSX](/jsx/00_overview_hub)、
[Flutter](/flutter/00_overview_hub)
の各チュートリアルで確認できます）。このリファレンスでは、
ダイアレクト間の対応関係、Aether 固有のプリミティブ、および
プラットフォーム間の動作の違いのみを解説します。

## ダイアレクト間のプリミティブ対応表とレイアウトルール

| カテゴリ | Compose (`.kt`) | SwiftUI (`.swift`) | JSX (`.tsx`) | Flutter (`.dart`) |
| :--- | :--- | :--- | :--- | :--- |
| **スタックとオーバーレイ** | `Column`, `Row`, `Box`, `LazyColumn` | `VStack`, `HStack`, `ZStack`, `ScrollView` | `<VStack>`, `<HStack>`, `<Box>`, `<ScrollView>` | `Column`, `Row`, `Stack`, `ListView` |
| **テキストとリッチテキスト** | `Text`, `buildAnnotatedString` | `Text`、連結された `Text` ラン | `<Text>`, `<h1>`–`<h6>`, `<p>`, `<strong>`, `<Link>` | `Text`, `Text.rich(TextSpan(...))` |
| **コントロールと入力** | `Button`, `OutlinedTextField`, `Switch`, `Checkbox`, `Slider`, `FilterChip`, `SegmentedButton` | `Button`, `TextField`, `Toggle`, `Slider`, `Picker` (`.segmented`), `DatePicker` | `<Button>`, `<Input>`, `<Switch>`, `<Checkbox>`, `<Slider>`, `<Chip>`, `<SegmentedControl>`, `<Picker>`, `<DatePicker>` | `ElevatedButton`, `TextField`, `Switch`, `Checkbox`, `Slider`, `FilterChip`, `SegmentedButton` |
| **進捗表示と折りたたみ** | `LinearProgressIndicator`, `CircularProgressIndicator` | `ProgressView`, `Gauge`, `DisclosureGroup` | `<ProgressBar>`, `<ActivityIndicator>`, `<Gauge>`, `<details>` | `LinearProgressIndicator`, `CircularProgressIndicator`, `ExpansionTile` |
| **ダイアログ、シート、アラート** | `AlertDialog`, `ModalBottomSheet`, `ModalNavigationDrawer` | `.alert`, `.sheet`, `NavigationSplitView` | `<Dialog>`, `<Modal>`, `<Drawer>`, `Aether.alert(...)` | `AlertDialog`, `showModalBottomSheet`, `Drawer` |
| **テーブル** | `Table`, `TableRow`, `TableCell` (`Modifier.colSpan`, `tableScope`) | `Grid`, `GridRow` | `<table>`, `<thead>`, `<tbody>`, `<tr>`, `<th>`, `<td>` | `DataTable`, `Table`, `TableRow` |

プラットフォーム間の主なレイアウトの違いは次のとおりです。

*   **`Box` の配置（`AE1080`）**: `Box` は単一セルの
    オーバーレイグリッドにコンパイルされます。子要素の配置には
    `justifyContent` や `alignContent` ではなく、
    `justifyItems` と `alignItems`（または Compose の
    `contentAlignment`）を使用してください。
*   **固定高のスクロール行（`AE1081`）**: `ScrollView` の
    `itemHeight` は、直下の子要素が自身の高さ（横スクロール
    リストでは幅）を上書きしない限り、スクロール軸に沿った固定の
    行サイズを設定します。
*   **テキストの子要素とリストのキー（`AE1012`、`AE1037`）**:
    テキストは `text=` プロパティではなく子要素
    （`<Text>Label</Text>`）として渡してください（`AE1012`）。
    また、`.map(...)` で繰り返される要素には安定した `key` を
    指定してください（`AE1037`）。
*   **静的な可視性オプション（`AE1088`）**: ビューポート追跡属性
    （`visibleRatio`、`exitRatio`、`dwellMs`、`once`、
    `visibilityGroup`）は、実行時バインディングではなく静的な
    アクションフィールドにコンパイルされます。

## ストリーミングと遅延サブツリー（`Suspense` と `LazyView`）

*   **`Suspense`**: ネストされた非同期クエリ、`<LazyView>`
    ルート、または `<McpApp>` フレームの読み込み中に、
    `fallback` サブツリー（Compose では `Fallback {}`、
    SwiftUI と JSX では `fallback:`）を表示します。
*   **`LazyView`**: 別のルート（`src` または `lazyTargetUrl`）が
    画面の 1 ビューポート以内に入った時点（`loading="lazy"`、
    デフォルト）、またはマウント直後（`loading="eager"`）に
    取得してマウントします。レイアウトシフトを防ぐには、
    `minHeight` でプレースホルダー領域を確保してください。
*   **リアクティブな `LazyView` ターゲット**: `src` には
    リアクティブ式（``src={`/flights/${tab}`}`` など）を
    指定できます。URL が変わると、Aether は進行中の読み込みを
    キャンセルし、新しいルートの準備が整うまで前のサブツリーを
    表示したまま維持し、古いサブツリーのライフサイクルスコープを
    破棄します。失敗時は最も近い `<ErrorBoundary>` に
    フォールバックします。ターゲットは同一オリジンのルートと
    `SECURITY_SAFE_URL` に制限されます。
*   **`SubtreeTemplate`**: ワイヤ上のノードを重複させることなく、
    繰り返し行全体でインスタンス化できる再利用可能な
    `templateId` サブツリーを宣言します。

## アイコン、Material Symbols、カスタム SVG {#icons-material-symbols-and-custom-svgs}

Aether はアイコンを静的に解決するため、モバイルバンドルには
参照されたグリフのみが含まれます。

*   **カタログアイコン（`150` 個のセマンティック名）**: `home`、
    `search`、`favorite`、`settings` などの名前は、iOS では
    ネイティブの SF Symbols として、Android、Web、Flutter では
    Material Symbols として描画されます。プレフィックスなしの
    不明な名前は `AE1093` の警告を出します。
*   **Material Symbols（`~2,500+` 個のグリフ）**: JSX
    （`<Icon name="material:rocket_launch" size={20}/>`）と
    SwiftUI（`Image(systemName: "material:rocket_launch")`）では
    `material:<name>`、Compose では `Icons.Default.<Name>`、
    Flutter では `Symbols.<name>` で任意のグリフを参照できます。
    タイプミスは編集距離に基づく候補付きのエラーになります
    （`AE1102`）。
*   **カスタムブランド SVG**: `aether_app_config.json` の
    `icons.custom.entries` に SVG ファイルを登録し、キーで
    参照します（`<Icon name="brand"/>`）。
*   **静的アイコンのルール**: 角のスタイルはアイコン単位の
    `Icons.Rounded.*` ではなく、`icon-style.family` トークンで
    アプリ全体に適用します（`AE1094`）。`fill`（`"outline"`
    または `"filled"`）は静的リテラルである必要があり（`AE1092`）、
    ビットマップアセットには `<Image>` を使用します（`AE1095`、
    `AE1096`）。また、制約のない実行時のアイコン文字列は、
    `icons.material.include` で許可リストに登録されていない限り
    `AE1103` の警告を出します。

## ジェスチャー、レート制限、遅延アクション

*   **サポートされるトリガー**: `onClick`（`onPress`、`onTap`）、
    `onLongPress`、`onDoubleTap`、`onAppear`、`onDisappear`、
    `onDragStart`、`onDragMove`、`onDragEnd`、および宣言的
    ドラッグ＆ドロップ（`draggable`、`dragData`、`onDrop`）に
    対応しています。文字列のイベントハンドラはエラーになり
    （`AE1011`）、デスクトップ専用のポインタホバーハンドラは
    モバイルで警告を出し（`AE1014`）、1 つのノードに未統合の
    `onDragEnd` ハンドラが複数ある場合は `AE2114` の警告が出ます。
*   **ドラッグの物理挙動、ピンチ、回転**: 状態に結び付けたドラッグ
    (`onDrag={(dx) => setX(dx)}`) には `dragBounds={{ minX: -600, maxX: 0 }}`
    (限界を超えると Apple プラットフォームではラバーバンド、それ以外では
    止まります。`behavior: 'clamp' | 'rubberBand'` で指定も可能)、
    `snapPointsX={[0, -300, -600]}` / `snapPointsY`（またはドラッグ開始時に
    測定したノード自身のサイズに対する割合：
    `snapPointsX={['0%', '-50%', '-100%']}`）、`snapIndexKey="page"`、
    `releaseSpring="spring(snappy)"` を指定できます。指を離すと値はプラット
    フォーム自身の減速でフリングし、最も近いスナップポイントへスプリングで
    移動します。`$event.snapIndex` は `onDragEnd` に渡されます。
    `onPinch={(s) => setScale(s)}` (`minScale` / `maxScale` 付き) と
    `onRotate={(deg) => setAngle(deg)}` は 2 本指のジェスチャーを結び付けます。
    Compose は `detectTransformGestures`、`transformable`、
    `Modifier.dragBounds` / `snapPoints` / `releaseSpring` を、SwiftUI は
    `MagnifyGesture`、`RotateGesture`、`.dragBounds` / `.snapPoints` /
    `.releaseSpring` を、Flutter は `GestureDetector(onScaleUpdate:)` と
    `DragPhysics` を変換します。不正な値は `AE1067` になります。
*   **ピンチと回転の制限**: `minScale` / `maxScale` や `minRotation` /
    `maxRotation` を超えると、両プラットフォームの写真ビューアと同様に
    抵抗しながら伸び、指を離すと戻ります（`transformBehavior="clamp"` は
    制限で止まります）。最後の指を離すと、`onPinchEnd`、続いて
    `onRotateEnd` がそれぞれ 1 回だけ `$event.scale`、`rotation`、`focalX`、
    `focalY`（ポインターの重心）付きで実行されます。Compose の `anchoredDraggable` はスナップポイントと
    インデックスキーに変換されます。
*   **スクロール連動ステート**: `const y = useScrollOffset('feed')`
    （または 0〜1 の `useScrollProgress`）は `id="feed"` のスクロール
    ビューのオフセットを読みます。スクロール中はフレームごとに 1 回だけ
    書き込まれ、スクロール可能な範囲にクランプされます。フェードや縮小する
    ヘッダー（`style={{ opacity: 1 - y / 200 }}`）のように描画のみの
    プロパティに使ってください。サイズ、位置、テキスト、クラス、
    バインドされたフラグが読むと `AE1106` になります。RTL では横スクロールは
    論理オフセット（右端が 0）を報告します。Compose は `rememberScrollState()` と
    `Modifier.verticalScroll(state)`（`state.value` を読む）を、SwiftUI は
    `.onScrollGeometryChange(for:of:action:)` を、Flutter は
    `controller.offset` をステートにコピーする `ScrollController` の
    リスナーを変換します。
*   **折りたたみヘッダー**: `<AppBar>`（`leading` 指定時は先頭のナビゲーション
    アイコン、続いてタイトルとアクション）と `<ScrollView>` を
    `<CollapsingHeader variant="large" leading>` で囲むと、各プラットフォーム
    自身の折りたたみアプリバーを描画します。Android、Flutter、Web では
    Material 3 の大・中・小のトップアプリバー、Apple プラットフォームでは
    `NavigationStack` 内でネイティブの iOS `.navigationTitle` + `.toolbar`
    （それ以外では iOS の大きなタイトル寸法）を使います。`behavior` は
    `exitUntilCollapsed`（既定。ツールバーの行まで縮む）、`enterAlways`
    （逆方向のスクロールで戻る）、`pinned` のいずれかで、`snap={false}` は
    近い端への吸着を止めます。`useCollapsedFraction('id')` は双方向で、
    折りたたみの度合い（0〜1）を描画のみの効果のために読み、`0` または `1` を
    書き込むとプラットフォーム自身のアニメーションで展開・折りたたみを実行
    します。Compose は `TopAppBarDefaults` のスクロール動作を持つ
    `LargeTopAppBar`（`navigationIcon`、`title`、`actions`）を、SwiftUI は
    `ScrollView` 上の大きな `.navigationTitle` を、Flutter は
    `CustomScrollView` 内の `SliverAppBar.large` を変換します。
*   **スクロールトランジション**: `<ScrollView>` 内の要素に
    `scrollTransition={{ opacity: 0.3, scale: 0.75 }}` を付けると、どちらの
    端からビューポートを出るときもスクロールに追従してフェードし縮小します。
    `{{ leading: {...}, trailing: {...} }}` で端ごとに指定できます
    （`offsetX`、`offsetY`（dp）、`rotation`（度）も可）。視差効果を減らす
    設定では不透明度だけが変わります。SwiftUI の
    `.scrollTransition { content, phase in ... }` はこれに変換され、Web では
    ブラウザが対応していれば CSS のビュータイムライン アニメーションとして
    動きます。Web では、スクロール連動の値を 1 つだけ読む不透明度と変形も、
    対応環境ではメインスレッド外で動くスクロール駆動の CSS アニメーション
    になります。
*   **ボトムシートのデテント**:
    `<BottomSheet open={open} detents={[0.25, 0.5, 1]} detentKey="sheetDetent"
    backgroundInteractionUpTo={0}>`（または
    `<Dialog presentation="bottomSheet">`）は `(0, 1]` の比率、`"300dp"` の
    高さ、または `"fit"`（`fit_content`）にスナップします。`detentKey` は
    双方向（0 始まりのアクティブなデテント番号）で、`dragIndicator` は
    プラットフォーム既定（iOS は 2 つ以上のデテントで表示、Material は常時
    表示）に従い、`backgroundInteractionUpTo` は指定したデテント番号まで背景の
    操作を有効に保ちます。SwiftUI の `.presentationDetents([...])` と
    `.presentationDragIndicator(...)` はこれらのフィールドに直接変換されます。
*   **デュアルサム レンジスライダー**:
    `<Slider inputStateKey="minPrice" rangeEndKey="maxPrice" min={0} max={100}
    step={5} minDistance={10} />` は 1 本のトラック上に 2 つのつまみを描画
    します（Android は Material 3 `RangeSlider`、iOS はつまみごとに調整可能な
    アクセシビリティを備えたカスタム 2 つまみスライダー、Flutter は
    `RangeSlider`、Web は対になった `<input type="range">`）。`min`、`max`、
    `step`、目盛り、ハプティクスの設定をそのまま再利用します。
*   **レート制限と遅延**: `Aether.debounce(ms, fn)`、
    `Aether.throttle(ms, fn)`、`Aether.delayed(ms, fn)`
    （Compose では `debounce(fn, ms)`、`throttle(fn, ms)`、
    `delayed(ms) { ... }`）を使用すると、UI スレッドをブロック
    せずに高頻度イベントのレート制限や時間差遷移の連鎖を
    ネイティブに行えます。

<!-- snippet: expr
const [query, setQuery] = useState("");
-->

```jsx
<Input
  placeholder="Search..."
  onChange={Aether.debounce(300, (e) => setQuery(e.target.value))}
/>
```

## 画像、動画、音声

*   **`<Image>` と `<picture>`**: `src`、`srcSet`、`alt`、
    `loading`（`"lazy"` または `"eager"`）、`fetchPriority`、
    および RTL ロケールで方向性のあるアイコンを自動反転する
    `autoMirror`（`mirrorInRtl`）をサポートします。モバイルでは、
    `<picture>` は OS デコーダが未対応の `<source>` 形式（AVIF や
    JPEG XL など）を自動的にスキップします。`<source>` の属性は
    静的文字列である必要があります（`AE1085`）。
*   **`<Video>` と `<Audio>`**: ネイティブ OS の再生コントロール
    （Android の `VideoView` と `MediaPlayer`、iOS の `AVPlayer`、
    Web の `<video>` と `<audio>`、Flutter の `VideoPlayer`）を
    描画し、`poster`、`playsInline`、`preload`、`recycler`
    （スクロールフィード内でのハードウェアデコーダの再利用）に
    対応しています。
*   **アダプティブストリーミングとメディアポリシー
    （`AE1097`、`AE2115`、`AE2116`）**:
    標準の `<Video>` はプログレッシブ MP4 と WebM をサポートします。
    HLS（`.m3u8`）、DASH（`.mpd`）、および `<track>` 字幕には
    メディア用ネイティブビューパッケージが必要です（`AE2115`）。
    `background`、`pip`、`remotePlayback`、`mediaSession` の
    オブジェクトリテラルは静的である必要があり（`AE1097`）、
    `aether_app_config.json` の `media` で有効化する必要が
    あります（`AE2116`）。

## トランジションとスプリング

プロパティの変化、表示、非表示は、すべてのプラットフォームでネイティブに
アニメーションします。各ダイアレクトの慣用的な書き方は、同じトランジション
トラックにコンパイルされます。

*   **変化**: JSX では `style={{ transition: 'opacity 200ms ease-out, transform spring' }}`、
    Compose では `animateFloatAsState(..., animationSpec = ...)` を読む修飾子、
    SwiftUI では `.animation(_:value:)`、Flutter では `AnimatedOpacity`、
    `AnimatedScale`、`AnimatedRotation`、`AnimatedSlide`、`AnimatedSize`、
    `AnimatedContainer`（`duration:`、`curve:`）を使います。不透明度、変形、
    背景色、文字色（`color`）、幅、高さはプロパティごとにアニメーションし、
    それ以外のプロパティはノードの再生時間を使います。SwiftUI では
    `withAnimation(.snappy) { expanded.toggle() }` が、同じ `View` の中で
    `.opacity`、`.scaleEffect`、`.rotationEffect`、`.offset`、`.background`、
    `.foregroundColor` が `expanded` を（直接、または計算プロパティ経由で）
    読むビューをアニメーションさせます。
*   **表示と非表示**: 条件付きで描画する JSX 要素の
    `enterFrom={{ opacity: 0, transform: 'translateY(16px)' }}` と
    `exitTo={{ opacity: 0 }}`、Compose の
    `AnimatedVisibility(enter = fadeIn() + slideInVertically(), exit = fadeOut())`、
    SwiftUI の `.transition(.opacity)`（`.scale`、`.offset`、`.move(edge:)`、
    `.slide`、`.asymmetric(...)`）、Flutter の `AnimatedSwitcher` を使います。
    表示のアニメーションは画面の最初の描画でも再生されます。パーセントの移動
    （`translateY(100%)`、Compose の `slideInVertically { it }`、SwiftUI の
    `.move(edge:)`）は、ノード自身のサイズのその割合だけスライドします。
*   **スプリング**: `spring` はプラットフォームのデフォルトのスプリングです
    （Android では Material 3、iOS では SwiftUI、ウェブでは訪問者の OS に
    従います）。CSS では `spring(snappy)`、`spring(bouncy)`、`spring(gentle)`、
    `spring(<剛性>, <減衰比>)`、Compose では `spring()`、
    `spring(dampingRatio, stiffness)`、`MaterialTheme.motionScheme.*Spec()`、
    SwiftUI では `.smooth`、`.snappy`、`.bouncy`、
    `.spring(response:dampingFraction:)`、`.interpolatingSpring(...)` を
    使います。イージング曲線（`tween(easing = FastOutSlowInEasing)`、
    `.easeInOut(duration:)`、`Curves.fastOutSlowIn`）は正確な cubic-bezier に
    コンパイルされます。
*   **診断**: どのトラックも保持できない `transition` や `enterFrom` の値は
    `AE1067` になります。宣言的な等価物がないアニメーション仕様、
    トランジション、曲線（`keyframes`、`.repeatForever()`、カスタムの `Curve`）
    は `AE2002` の警告になり、値は目標値に即座に変わります。

## SVG と 2D Canvas {#svg-and-2d-canvas}

*   **宣言的 `<svg>`**: ベクター図形に加えて `<animate>` と
    `<animateTransform>` をサポートします（JSX では `<svg>`、
    Compose では `rememberInfiniteTransition` を組み合わせた
    `Canvas`、SwiftUI では `Canvas` を組み合わせた
    `TimelineView(.animation)`、Flutter では
    `AnimationController` を組み合わせた `CustomPaint` として
    記述します）。クライアントスクリプトなしで動作し、ブラウザは
    ネイティブ SMIL を実行し（画面外や `prefers-reduced-motion`
    有効時は一時停止）、モバイルランタイムはコンパイル済みの
    `AE2D` バイナリディスプレイリストを再生します。イベント
    ベースの `begin="click"` トリガーは拒否され（`AE1066`）、
    各 SVG の上限はアニメーション 256 個、グループ階層 32 段です。
*   **手続き型 `<canvas>`**: JSX の `onDraw`
    （`<canvas width={300} height={120} onDraw={...} />`）、
    Compose の `Canvas(animate = true)`、SwiftUI の
    `ScriptCanvas(onDraw:)`、または Flutter のアニメーション付き
    `CustomPaint` を介して、イミディエイトモードの 2D フレームを
    描画します。再描画を制御するには `animate`、`targetFps`
    （`30`、`60`、または `120`）、`watch` を設定します。

## エージェントツール（`useTool`）と `<McpApp>`

*   **`useTool(name, options)`**: Web（WebMCP の
    `document.modelContext`）、Android（`AgentTools`、および
    `"agent_tools"` で `"android_app_functions": true` を設定した
    場合は Android 16 の AppFunctions）、iOS（`Intents.shared` と
    生成された App Intents）、Flutter（`AgentToolBridge`）に
    わたって、画面のアクションやフォームをエージェントに
    公開します。

```tsx
export default function Cart() {
  const [coupon, setCoupon] = useState("");
  useTool("apply_coupon", {
    description: "Apply a promo code to the active cart",
    parameters: {
      code: { type: "string", description: "Promo code", required: true },
    },
    execute: (args) => {
      setCoupon(args.code);
      return `Applied ${args.code}`;
    },
  });
  return <Text>{coupon}</Text>;
}
```

    ツール名とパラメータ名は 30 文字以内、説明は 500 文字以内
    （パラメータは `150` 文字以内）に収めてください（上限を超える
    メタデータは `AE1098` でハッシュ化または切り詰められ、無効な
    宣言は `AE1100` で検出されます）。ツールの戻り値は最大 `1,500`
    文字（入力 JSON は最大 `256 KiB`）です。信頼されていない
    ルートでは、ユーザーが送信を確認できるよう、
    `consequential: true` のツールは `autoSubmit` なしで `<form>`
    （`form: "<id>"`）に紐付ける必要があります（`AE1099`）。

*   **`<McpApp>`**: `<Suspense>` と `<ErrorBoundary>` の内部に
    `ui://` MCP App リソース（SEP-1865）を埋め込みます。独自の
    `export const mcpApp` 画面ではネイティブの `format: "aether"`
    描画をネゴシエートし、外部 HTML リソースではサンドボックス化
    された不透明オリジンのウェブフレームを使用します。詳しくは、
    [ライブ A2UI サーフェスをストリーミングする](a2ui)および
    [ウェブに埋め込む](web#publish-a-screen-as-an-mcp-app)
    をご覧ください。

## 次のステップ

*   [ネイティブビュー](native_views)で、カスタムプラットフォーム
    ウィジェットやサンドボックス化された HTML を埋め込む。
*   [状態、ストレージ、フォーム](state)で、状態スコープ、
    エンティティキャッシュ、サーバーデルタを設定する。
*   [テーマとスタイル](theming)で、W3C デザイントークンを使って
    コンポーネントのスタイルを設定する。
