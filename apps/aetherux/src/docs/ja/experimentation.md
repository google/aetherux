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
title: "実験を実行する"
sidebar_title: "実験を実行する"
description: "新しいアプリストアリリースを行わずに、Android、iOS、ウェブ、Flutter 全体でマルチプラットフォームの A/B レイアウトバリアントを配信し、フィーチャーフラグを評価します。"
layout: "default"
---

Aether はレイアウト層で A/B ルートバリアントと
フィーチャーフラグを評価するため、新しいクライアントバイナリを
公開することなく、Android、iOS、ウェブ、Flutter 全体で
UI の実験を配信できます。

## ヘッダーベースのバリアントルーティング

リバースプロキシ、CDN エッジ、バックエンドルーターは、
`X-Aether-Variant` リクエストヘッダーを設定することで、
レンダリング前にルートレイアウト全体を切り替えることができます。

```http
GET /checkout HTTP/1.1
Host: sdui.example.com
X-Aether-Variant: checkout_v2_express
```

```mermaid
%%{aether: {mirrorInRtl: true}}%%
flowchart LR
    Req["クライアントリクエスト (/checkout)"] --> Edge["エッジルーター (X-Aether-Variant)"]
    Edge -->|control| Base["checkout.pb (標準)"]
    Edge -->|checkout_v2_express| Exp["checkout_v2_express.pb (1 クリック)"]
```

`aether server` は、リクエストされたバリアント識別子に
一致するコンパイル済みの `.pb` または SSR HTML を解決して
配信し、該当するバリアントが存在しない場合はベースルートに
フォールバックします。

## ルート内のフィーチャーフラグ

単一の画面内でよりきめ細かい実験を行うには、Compose では
`rememberExperiment`、SwiftUI では
`@AetherExperiment`、JSX では
`useExperiment`（または
`sys.experiments.<flag>`）、Flutter では
`@Experiment` を使用して、真偽値または文字列のフラグを
読み取ります。

=== "Compose"

<!-- snippet: file
data class Review(val id: String, val text: String)
@Composable fun NewReviewCardComponent(reviews: List<Review>) { Text("NewReviewCardComponent") }
-->

```kotlin
@Composable
fun ProductReviewSection(reviews: List<Review>) {
  val enableNewReviewCard = rememberExperiment("enableNewReviewCard", false)

  Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
    if (enableNewReviewCard) {
      NewReviewCardComponent(reviews = reviews)
    }
  }
}
```

=== "SwiftUI"

```swift
import SwiftUI

struct ProductReviewSection: View {
  @AetherExperiment("enableNewReviewCard", fallback: false)
  private var enableNewReviewCard: Bool

  var body: some View {
    VStack(alignment: .leading, spacing: 12) {
      if enableNewReviewCard {
        Text("New Review Card")
      }
    }
  }
}
```

=== "JSX"

<!-- snippet: file
function NewReviewCardComponent({ reviews }) { return <Text>{reviews.length} reviews</Text>; }
-->

```jsx
export default function ProductReviewSection({ reviews }) {
  const enableNewReviewCard = useExperiment("enableNewReviewCard", false);

  return (
    <VStack style={{ gap: 12 }}>
      {enableNewReviewCard && (
        <NewReviewCardComponent reviews={reviews} />
      )}
    </VStack>
  );
}
```

=== "Flutter"

<!-- snippet: file
class Review { const Review(); }
class NewReviewCardComponent extends StatelessWidget {
  const NewReviewCardComponent({super.key, required this.reviews});
  final List<Review> reviews;
  @override
  Widget build(BuildContext context) => const SizedBox.shrink();
}
-->

```dart
class ProductReviewSection extends StatefulWidget {
  const ProductReviewSection({super.key, required this.reviews});
  final List<Review> reviews;

  @override
  State<ProductReviewSection> createState() => _ProductReviewSectionState();
}

class _ProductReviewSectionState extends State<ProductReviewSection> {
  @Experiment('enableNewReviewCard')
  bool enableNewReviewCard = false;

  @override
  Widget build(BuildContext context) {
    return Column(
      spacing: 12,
      children: [
        if (enableNewReviewCard)
          NewReviewCardComponent(reviews: widget.reviews),
      ],
    );
  }
}
```

## サーバーサイドの実験アダプター

C++、Go、Java、または Rust バックエンド内に Aether を
インプロセスで埋め込む場合、エンジンは `AetherConfigHooks`
コールバックを通じてリクエストごとにフラグ値を解決します
（[インプロセスネイティブ FFI とホスト
アダプター](server#in-process-native-ffi-and-host-adapters)
を参照）。OpenFeature、LaunchDarkly、Statsig、
または社内のバケッティングサービスと連携したリクエスト
スコープのコンテキストハンドルを
`aether_transcode_screen` に渡します。

```cpp
AetherBuffer response = aether_transcode_screen(
    engine,
    "/checkout",
    state_proto,
    state_len,
    static_cast<AetherRequestHandle*>(request_context),
    &status);
```

## エクスポージャーのテレメトリー

Aether が単独でサードパーティのアナリティクス呼び出しを
送信することはありません。バリアントが実際に描画された際に
[ホスト関数](host_functions)を呼び出し、その呼び出しを
ホストアプリのテレメトリーパイプラインに転送することで、
実験のエクスポージャーを記録します。

<!-- snippet: host
class AnalyticsTracker { fun logEvent(name: String, params: Map<String, String?>) {} }
val analyticsTracker = AnalyticsTracker()
-->

```kotlin
// Triggered from the route when the variant renders:
//   Aether.host("analytics.exposure", "experiment" to "enableNewReviewCard", "variant" to "on")
HostFunctionRegistry.register("analytics.exposure") { call ->
  analyticsTracker.logEvent(
    "aether_experiment_exposure",
    mapOf(
      "experiment" to call.args["experiment"],
      "variant" to call.args["variant"],
    ),
  )
  null
}
```

## 次のステップ

*   [サーバーを設定する](server): インプロセス FFI
    配信向けに `AetherConfigHooks` を接続します。
*   [ホスト関数](host_functions): エクスポージャーや
    カスタムイベントを Android、iOS、ウェブ、
    Flutter にブリッジします。
*   [プライバシーとデータの取り扱い](privacy):
    Aether のゼロテレメトリーランタイム保証を確認します。
