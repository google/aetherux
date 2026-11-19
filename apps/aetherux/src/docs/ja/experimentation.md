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
title: "実験と A/B テスト"
layout: "default"
---

Aether はレイアウト層でマルチプラットフォームの A/B テストと機能フラグをサポートしているため、新しいクライアント バイナリをリリースすることなく、Android、iOS、ウェブ全体に UI 実験を展開できます。

## アーキテクチャ

バックエンドや CDN がコンパイル済みレイアウトを動的に配信するため、画面がレンダリングされる前にユーザーを実験バリアントにルーティングできます。

```text
Client Request (User ID: 84920)
       │
       ▼
Edge Router / Proxy (Bucketing Rule: 50/50 Variant A / Variant B)
       │
       ├─► Variant A (Standard Checkout Flow)
       └─► Variant B (Simplified 1-Click Checkout Flow)
```

## ヘッダーベースのバリアント ルーティング

リバース プロキシや CDN エッジは、`X-Aether-Variant` リクエスト ヘッダーを設定することでレイアウト バリアントを選択できます。

```http
GET /checkout HTTP/1.1
Host: sdui.example.com
X-Aether-Variant: checkout_v2_express
```

Aether サーバーは、リクエストされたバリアント識別子に一致するレイアウトを解決して配信します。

## ルート内の機能フラグ

JSX では `useExperiment`（または `sys.experiments.<flag>`）、Compose では
`rememberExperiment`、Dart では `Aether.experiment('<flag>')`
を使用して、レイアウト式内で機能フラグを評価できます。

\=== "Compose"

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

\=== "SwiftUI"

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

\=== "Flutter"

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

## サーバーサイドの実験アダプタ

バックエンド サービス（C++、Java、Go、Rust など）からインプロセスでレイアウトを配信する場合、Aether エンジンはホストに登録された `AetherConfigHooks` コールバックを通じて機能フラグを解決します（[インプロセス ネイティブ FFI とホスト アダプタ](server#in-process-native-ffi-and-host-adapters)を参照）。

ホストサービスは、リクエスト コンテキスト ハンドルを `aether_transcode_screen` に渡すことで、リクエスト スコープの実験システム（OpenFeature、LaunchDarkly、Statsig、社内バケッティング サービスなど）を評価します。

```cpp
// Pass the request-scoped experiment context to Aether
AetherBuffer response = aether_transcode_screen(
    engine,
    "/checkout",
    state_proto,
    state_len,
    static_cast<AetherRequestHandle*>(request_context),
    &status);
```

## エクスポージャー テレメトリー

Aether がエクスポージャー
イベントを自動で送信することはありません。分析パイプラインにインプレッションを記録するには、試験運用バリアントがレンダリングされたときに[ホスト関数](host_functions)を通じてエクスポージャーを報告させ、ホストアプリでその呼び出しを記録します。

<!-- snippet: host
class AnalyticsTracker { fun logEvent(name: String, params: Map<String, String?>) {} }
val analyticsTracker = AnalyticsTracker()
-->

```kotlin
// The variant reports its exposure when it renders:
//   Aether.host("analytics.exposure", "experiment" to "enableNewReviewCard", "variant" to "on")
// The host app records it in its analytics pipeline.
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
